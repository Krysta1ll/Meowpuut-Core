//! `mkd_layout_*` and `mkd_build_thm` (`include/meowpuut.h`, Mew v2 draft: layout entry points over MLI1 / MLY1 /
//! MLC1, and the build over the ids they hand out), plan C3.
//!
//! Every entry point takes the theme handle (`MKDThm`, C2's, `kdl/thm.rs`). What a handle owns for layout is a
//! [`LayoutSlot`]: the two-entry caches of LAYOUT.md §10 and the theme's layout rules, decoded from the THM on first
//! use. Slots are registered here so `mkd_release_bakes` lets every handle's solves go with the other caches.
//! The `#[no_mangle]` entries are thin: they forward to the generic functions below, which the tests drive through a
//! plain handle type.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use meowpuut_kdl::builder::{build_thm, layout_theme_of_thm, BridgeError, BuildParams, BuildThmError, KeyFace, ThmBuildError};
use meowpuut_kdl::layout::{hit, mly, LayoutCache, LayoutTheme};
use meowpuut_kdl::thm::Thm;

use super::thm::MKDThm;
use super::{buffer_out, slice_in, str_in, MKDBuffer, ERR_ARG, ERR_INTERNAL, ERR_SCRIPT};

pub(crate) const ERR_LAYOUT_INPUT: i32 = -34;
const ERR_STRUCT_SIZE: i32 = -33;
const ERR_THM_VERSION: i32 = -32;

/// What one theme handle keeps for layout: the caches and the rules (decoded on first use).
#[derive(Default)]
pub(crate) struct LayoutSlot {
    inner: Mutex<SlotInner>,
}

#[derive(Default)]
struct SlotInner {
    cache: LayoutCache,
    theme: Option<LayoutTheme>,
}

/// Every live slot, so `mkd_release_bakes` can reach the caches of handles it was not given.
static SLOTS: Mutex<Vec<Weak<LayoutSlot>>> = Mutex::new(Vec::new());

/// A new slot for a handle, registered for release. Dead entries are dropped as they are met.
pub(crate) fn new_slot() -> Arc<LayoutSlot> {
    let slot = Arc::new(LayoutSlot::default());
    let mut all = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
    all.retain(|w| w.strong_count() > 0);
    all.push(Arc::downgrade(&slot));
    slot
}

/// `mkd_release_bakes`: every handle's cached solves go (the rules stay; the next resolve solves again, byte for byte).
pub(crate) fn release_all() {
    let all = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
    for slot in all.iter().filter_map(Weak::upgrade) {
        slot.inner.lock().unwrap_or_else(PoisonError::into_inner).cache.release();
    }
}

/// Solves, caches and rules for a handle: what the entry points need of it.
#[allow(dead_code)]
pub(crate) trait LayoutHost {
    /// Runs `f` on the handle's cache and the theme's layout rules; `Err` when the rules cannot be read.
    fn with_layout<R>(&self, f: impl FnOnce(&mut LayoutCache, &LayoutTheme) -> R) -> Result<R, i32>;
}

/// A handle that also holds an opened THM (what `mkd_build_thm` draws from).
pub(crate) trait ThmHost: LayoutHost {
    fn thm(&self) -> Thm<'_>;
}

impl LayoutSlot {
    /// [`LayoutHost::with_layout`] for a handle with a slot: the rules are decoded from `thm` the first time.
    pub(crate) fn with<'a, R>(&self, thm: impl FnOnce() -> Thm<'a>, f: impl FnOnce(&mut LayoutCache, &LayoutTheme) -> R) -> Result<R, i32> {
        let mut g = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if g.theme.is_none() {
            g.theme = Some(layout_theme_of_thm(&thm()).map_err(|_| ERR_THM_VERSION)?);
        }
        let SlotInner { cache, theme } = &mut *g;
        Ok(f(cache, theme.as_ref().expect("set above")))
    }
}

impl LayoutHost for MKDThm {
    fn with_layout<R>(&self, f: impl FnOnce(&mut LayoutCache, &LayoutTheme) -> R) -> Result<R, i32> {
        self.layout_slot().with(|| self.thm(), f)
    }
}

impl ThmHost for MKDThm {
    #[allow(unsafe_code)]
    fn thm(&self) -> Thm<'_> {
        // SAFETY: an open handle: its bytes are mapped and unchanged until close (the `mkd_thm_open` contract).
        Thm::from_checked(unsafe { self.bytes() }, self.index().clone())
    }
}

/// `MKDLayoutBox`: a frame in keyboard view points.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MKDLayoutBox {
    cx: f32,
    cy: f32,
    w: f32,
    h: f32,
    angle: f32,
}

impl MKDLayoutBox {
    pub(crate) fn to_array(self) -> [f32; 5] {
        [self.cx, self.cy, self.w, self.h, self.angle]
    }
}

const TARGET_KEYS: u8 = 0;
const TARGET_CELLS: u8 = 1;
const TARGET_ITEMS: u8 = 2;

/// Runs `f` on the handle; a panic is an internal error, never an unwind across the ABI.
///
/// # Safety
/// `h` is NULL or a valid handle for the call.
#[allow(unsafe_code)]
unsafe fn with_host<H: LayoutHost, T>(h: *const H, f: impl FnOnce(&mut LayoutCache, &LayoutTheme) -> Result<T, i32>) -> Result<T, i32> {
    if h.is_null() {
        return Err(ERR_ARG);
    }
    // SAFETY: non-null and valid per the caller contract.
    let host = unsafe { &*h };
    catch_unwind(AssertUnwindSafe(|| host.with_layout(f).and_then(|r| r))).unwrap_or(Err(ERR_INTERNAL))
}

/// `mkd_thm_layout_parts`: which parts the theme's layout rules move (`LayoutTheme::parts`); 0 = none.
///
/// # Safety
/// `h` follows [`with_host`]; `out` is a valid pointer.
#[allow(unsafe_code)]
pub(crate) unsafe fn layout_parts<H: LayoutHost>(h: *const H, out: *mut u32) -> i32 {
    if out.is_null() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    match unsafe { with_host(h, |_, theme| Ok(theme.parts())) } {
        Ok(p) => {
            // SAFETY: non-null and writable per the caller contract.
            unsafe { out.write(p) };
            0
        }
        Err(code) => code,
    }
}

/// `mkd_layout_resolve`: `MLI1` in, `MLY1` out; the page is cached under the `layout_id` it carries.
///
/// # Safety
/// `h` follows [`with_host`]; `mli` points to `mli_len` readable bytes; `out_mly` is a valid pointer.
#[allow(unsafe_code)]
pub(crate) unsafe fn layout_resolve<H: LayoutHost>(h: *const H, mli: *const u8, mli_len: usize, out_mly: *mut MKDBuffer) -> i32 {
    if out_mly.is_null() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    let Some(mli) = (unsafe { slice_in(mli, mli_len) }) else { return ERR_ARG };
    // SAFETY: forwarded caller contract.
    let solved = unsafe { with_host(h, |cache, theme| cache.resolve(mli, theme).map(|l| mly::encode(&l)).map_err(|e| e.code())) };
    match solved {
        Ok(bytes) => {
            // SAFETY: non-null and writable per the caller contract.
            unsafe { out_mly.write(buffer_out(bytes)) };
            0
        }
        Err(code) => code,
    }
}

/// `mkd_layout_cells`: `MLC1` request in, `MLC1` result out, for a page `layout_id` names.
///
/// # Safety
/// As [`layout_resolve`], for `mlc` / `out_mlc`.
#[allow(unsafe_code)]
pub(crate) unsafe fn layout_cells<H: LayoutHost>(
    h: *const H,
    layout_id: u64,
    mlc: *const u8,
    mlc_len: usize,
    out_mlc: *mut MKDBuffer,
) -> i32 {
    if out_mlc.is_null() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    let Some(mlc) = (unsafe { slice_in(mlc, mlc_len) }) else { return ERR_ARG };
    // SAFETY: forwarded caller contract.
    let laid = unsafe { with_host(h, |cache, theme| cache.cells(layout_id, mlc, theme).map(|c| c.encode()).map_err(|e| e.code())) };
    match laid {
        Ok(bytes) => {
            // SAFETY: non-null and writable per the caller contract.
            unsafe { out_mlc.write(buffer_out(bytes)) };
            0
        }
        Err(code) => code,
    }
}

/// `mkd_layout_hit`: the index at `(x, y)`, or −1. Target 0 keys (`layout_id`), 1 cells (`cells_id`, at `scroll`),
/// 2 the chevron (0) and idle items (1 + index).
///
/// # Safety
/// `h` follows [`with_host`]; `out_index` is a valid pointer.
#[allow(unsafe_code, clippy::too_many_arguments)]
pub(crate) unsafe fn layout_hit<H: LayoutHost>(
    h: *const H,
    layout_id: u64,
    cells_id: u64,
    target: u8,
    scroll: f32,
    x: f32,
    y: f32,
    out_index: *mut i32,
) -> i32 {
    if out_index.is_null() || !(x.is_finite() && y.is_finite() && scroll.is_finite()) {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    let found = unsafe {
        with_host(h, |cache, _| match target {
            TARGET_KEYS => cache.layout(layout_id).map(|l| hit::hit_key(&l, x, y)).map_err(|e| e.code()),
            // Cells laid for another page (the keyboard turned, a new page): never answered with this page's id.
            TARGET_CELLS => cache.cells_by_id(cells_id).map_err(|e| e.code()).and_then(|c| if c.layout_id == layout_id { Ok(c.hit(x, y, scroll)) } else { Err(ERR_LAYOUT_INPUT) }),
            TARGET_ITEMS => cache.layout(layout_id).map(|l| hit::hit_item(&l, x, y)).map_err(|e| e.code()),
            _ => Err(ERR_ARG),
        })
    };
    match found {
        Ok(i) => {
            // SAFETY: non-null and writable per the caller contract.
            unsafe { out_index.write(i.map_or(-1, |i| i as i32)) };
            0
        }
        Err(code) => code,
    }
}

/// `mkd_layout_cell_at`: a cell's frame at `scroll` (pinned cells ignore it), in view points.
///
/// # Safety
/// `h` follows [`with_host`]; `out` is a valid pointer.
#[allow(unsafe_code)]
pub(crate) unsafe fn layout_cell_at<H: LayoutHost>(h: *const H, cells_id: u64, index: u16, scroll: f32, out: *mut MKDLayoutBox) -> i32 {
    if out.is_null() || !scroll.is_finite() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract.
    let framed = unsafe {
        with_host(h, |cache, _| {
            let cells = cache.cells_by_id(cells_id).map_err(|e| e.code())?;
            cells.cell_at(usize::from(index), scroll).ok_or(ERR_ARG)
        })
    };
    match framed {
        Ok([cx, cy, w, h, angle]) => {
            // SAFETY: non-null and writable per the caller contract.
            unsafe { out.write(MKDLayoutBox { cx, cy, w, h, angle }) };
            0
        }
        Err(code) => code,
    }
}

/// `MKDKeyFace`: the text on one key.
#[repr(C)]
pub struct MKDKeyFace {
    pub(crate) text: *const u8,
    pub(crate) text_len: usize,
    pub(crate) hint: *const u8,
    pub(crate) hint_len: usize,
    pub(crate) icon_id: u8,
    pub(crate) flags: u8,
    pub(crate) label_pt: u8,
    pub(crate) reserved0: u8,
    pub(crate) reserved1: u32,
}

/// `MKDCellText`.
#[repr(C)]
pub struct MKDCellText {
    text: *const u8,
    text_len: usize,
}

impl MKDCellText {
    pub(crate) fn new(t: &str) -> Self {
        Self { text: t.as_ptr(), text_len: t.len() }
    }
}

/// `MKDEnv` (MDL1.md §13.1): the theme's `env` picks read it (`known` says which of power, mode and field_kind the host gave).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MKDEnv {
    daypart: u8,
    season: u8,
    weather: u8,
    temp: u8,
    battery: u8,
    power: u8,
    festival: u8,
    mode: u8,
    field_kind: u8,
    /// bit0 `power`, bit1 `mode`, bit2 `field_kind` were supplied; bits 3–7 are ignored.
    known: u8,
    reserved: [u8; 2],
}

impl MKDEnv {
    /// Every axis within MDL1.md §13.1's range (`festival` is an index the theme language bounds, not the ABI).
    fn in_range(&self) -> bool {
        self.daypart <= 4 && self.season <= 4 && self.weather <= 7 && self.temp <= 3 && self.battery <= 4 && self.power <= 3 && self.mode <= 4 && self.field_kind <= 4
    }

    /// The 12 wire bytes in struct order (the JNI blob carries them verbatim).
    pub fn from_bytes(b: [u8; 12]) -> Self {
        Self {
            daypart: b[0],
            season: b[1],
            weather: b[2],
            temp: b[3],
            battery: b[4],
            power: b[5],
            festival: b[6],
            mode: b[7],
            field_kind: b[8],
            known: b[9],
            reserved: [b[10], b[11]],
        }
    }
}

/// `MKDBuildInput` (`struct_size` 96). No geometry: the keys, bar and cells come from the ids.
#[repr(C)]
pub struct MKDBuildInput {
    pub(crate) struct_size: u32,
    pub(crate) flags: u32,
    pub(crate) layout_id: u64,
    pub(crate) cells_id: u64,
    pub(crate) env: MKDEnv,
    pub(crate) scroll: f32,
    pub(crate) clock_ms: f32,
    pub(crate) popup_key: u16,
    pub(crate) palette_index: u8,
    pub(crate) effects_tier: u8,
    pub(crate) glass_shape_override: u8,
    pub(crate) glyph_scene: u8,
    pub(crate) replay_max_version: u8,
    pub(crate) studio_flags: u8,
    pub(crate) reserved1: u32,
    pub(crate) glyph_distance: i64,
    pub(crate) faces: *const MKDKeyFace,
    pub(crate) face_count: usize,
    pub(crate) cell_texts: *const MKDCellText,
    pub(crate) cell_text_count: usize,
}

pub(crate) const BUILD_INPUT_SIZE: u32 = 96;

fn build_error_code(e: &BuildThmError) -> i32 {
    match e {
        BuildThmError::Bridge(BridgeError::NoRequest) => -30,
        BuildThmError::Bridge(_) => ERR_LAYOUT_INPUT,
        BuildThmError::Build(ThmBuildError::ModlSchema) => ERR_THM_VERSION,
        BuildThmError::Build(ThmBuildError::Build(_)) => ERR_SCRIPT,
    }
}

/// `mkd_build_thm`: the keyboard `MDL1` of an opened THM over the page `layout_id` names (and the cells `cells_id`
/// names; 0 is the idle row). Takes ids and the texts, never geometry.
///
/// # Safety
/// `h` is an open handle; `input` and `out_mdl` are valid pointers; every pointer inside `input` follows `slice_in`.
#[allow(unsafe_code)]
pub(crate) unsafe fn build_thm_entry<H: ThmHost>(h: *const H, input: *const MKDBuildInput, out_mdl: *mut MKDBuffer) -> i32 {
    if h.is_null() || input.is_null() || out_mdl.is_null() {
        return ERR_ARG;
    }
    // SAFETY: non-null and readable per the caller contract.
    let input = unsafe { &*input };
    if input.struct_size != BUILD_INPUT_SIZE {
        return ERR_STRUCT_SIZE;
    }
    if !(input.clock_ms.is_finite() && input.scroll.is_finite()) || input.clock_ms < 0.0 || !input.env.in_range() {
        return ERR_ARG;
    }
    // SAFETY: forwarded caller contract for both arrays.
    let (Some(raw_faces), Some(raw_texts)) = (unsafe { slice_in(input.faces, input.face_count) }, unsafe { slice_in(input.cell_texts, input.cell_text_count) }) else {
        return ERR_ARG;
    };
    let mut faces = Vec::with_capacity(raw_faces.len());
    for f in raw_faces {
        // SAFETY: forwarded caller contract for each string.
        let (Some(text), Some(hint)) = (unsafe { str_in(f.text, f.text_len) }, unsafe { str_in(f.hint, f.hint_len) }) else { return ERR_ARG };
        faces.push(KeyFace { text, hint, icon_id: f.icon_id, flags: f.flags, label_pt: f.label_pt });
    }
    let mut cell_texts = Vec::with_capacity(raw_texts.len());
    for t in raw_texts {
        // SAFETY: forwarded caller contract for each string.
        let Some(text) = (unsafe { str_in(t.text, t.text_len) }) else { return ERR_ARG };
        cell_texts.push(text);
    }
    let params = BuildParams {
        flags: input.flags,
        scroll: input.scroll,
        clock_ms: input.clock_ms,
        popup_key: input.popup_key,
        palette_index: input.palette_index,
        effects_tier: input.effects_tier,
        glass_shape_override: input.glass_shape_override,
        glyph_scene: input.glyph_scene,
        glyph_distance: input.glyph_distance,
        env: meowpuut_kdl::builder::Env {
            daypart: input.env.daypart,
            season: input.env.season,
            weather: input.env.weather,
            temp: input.env.temp,
            battery: input.env.battery,
            power: input.env.power,
            festival: input.env.festival,
            mode: input.env.mode,
            field_kind: input.env.field_kind,
            known: input.env.known,
        },
        faces,
        cell_texts,
    };
    // SAFETY: an open handle per the caller contract.
    let built = unsafe {
        with_host(h, |cache, _| {
            let layout = cache.layout(input.layout_id).map_err(|e| e.code())?;
            let cells = if input.cells_id == 0 {
                None
            } else {
                let c = cache.cells_by_id(input.cells_id).map_err(|e| e.code())?;
                // Cells laid for another page would draw at the wrong places, silently.
                if c.layout_id != input.layout_id {
                    return Err(ERR_LAYOUT_INPUT);
                }
                Some(c)
            };
            Ok((layout, cells))
        })
    };
    let (layout, cells) = match built {
        Ok(v) => v,
        Err(code) => return code,
    };
    // SAFETY: an open handle per the caller contract.
    let thm = unsafe { &*h }.thm();
    match catch_unwind(AssertUnwindSafe(|| build_thm(&thm, &layout, cells.as_deref(), &params))) {
        Ok(Ok(mdl)) => {
            // SAFETY: non-null and writable per the caller contract.
            unsafe { out_mdl.write(buffer_out(mdl)) };
            0
        }
        Ok(Err(e)) => build_error_code(&e),
        Err(_) => ERR_INTERNAL,
    }
}

/// Which parts the theme's `layout {}` rules move: bit0 keys, bit1 bar, bit2 candidate cells, bit3 cats and idle items.
/// 0 means the host keeps its own layout for everything (and need never resolve).
///
/// # Safety
/// `h` is an open handle; `out` is a valid pointer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_thm_layout_parts(h: *mut MKDThm, out: *mut u32) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { layout_parts(h, out) }
}

/// Solves one page: `MLI1` in, `MLY1` out, cached under the `layout_id` it carries.
///
/// # Safety
/// `h` is an open handle; `mli` points to `mli_len` readable bytes; `out_mly` is a valid pointer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_layout_resolve(h: *mut MKDThm, mli: *const u8, mli_len: usize, out_mly: *mut MKDBuffer) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { layout_resolve(h, mli, mli_len, out_mly) }
}

/// Lays out candidate cells on a solved page: `MLC1` request in, `MLC1` result out.
///
/// # Safety
/// As `mkd_layout_resolve`, for `mlc` and `out_mlc`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_layout_cells(h: *mut MKDThm, layout_id: u64, mlc: *const u8, mlc_len: usize, out_mlc: *mut MKDBuffer) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { layout_cells(h, layout_id, mlc, mlc_len, out_mlc) }
}

/// The key (target 0), cell (1) or chevron / idle item (2) at `(x, y)`; `*out_index` is −1 when nothing is hit.
///
/// # Safety
/// `h` is an open handle; `out_index` is a valid pointer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_layout_hit(
    h: *mut MKDThm,
    layout_id: u64,
    cells_id: u64,
    target: u8,
    scroll: f32,
    x: f32,
    y: f32,
    out_index: *mut i32,
) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { layout_hit(h, layout_id, cells_id, target, scroll, x, y, out_index) }
}

/// A candidate cell's frame at a scroll offset (pinned cells ignore it), in view points.
///
/// # Safety
/// `h` is an open handle; `out` is a valid pointer.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_layout_cell_at(h: *mut MKDThm, cells_id: u64, index: u16, scroll: f32, out: *mut MKDLayoutBox) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { layout_cell_at(h, cells_id, index, scroll, out) }
}

/// The keyboard draw list over a solved page (`mkd_layout_resolve`'s id): see `build_thm_entry`.
///
/// # Safety
/// `h` is an open handle; `input` and `out_mdl` are valid pointers; the pointers inside `input` are readable.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_build_thm(h: *mut MKDThm, input: *const MKDBuildInput, out_mdl: *mut MKDBuffer) -> i32 {
    // SAFETY: forwarded caller contract.
    unsafe { build_thm_entry(h, input, out_mdl) }
}

#[cfg(test)]
mod tests {
    use super::super::mkd_free_buffer;
    use super::*;
    use meowpuut_kdl::layout::mlc::{CellIn, CellKind, CellRequest};
    use meowpuut_kdl::layout::mli::DeckPlan;
    use meowpuut_kdl::layout::{Idiom, LayoutInput, RowAlign, Slot, SlotClass, SlotRole};

    struct Handle {
        cache: std::sync::Mutex<LayoutCache>,
        theme: LayoutTheme,
    }

    impl LayoutHost for Handle {
        fn with_layout<R>(&self, f: impl FnOnce(&mut LayoutCache, &LayoutTheme) -> R) -> Result<R, i32> {
            Ok(f(&mut self.cache.lock().unwrap(), &self.theme))
        }
    }

    fn mli(view_w: f32) -> Vec<u8> {
        let mut slots = Vec::new();
        for row in 0..2u8 {
            for col in 0..4u8 {
                slots.push(Slot {
                    row,
                    col,
                    role: SlotRole::Character,
                    class: SlotClass::Plain,
                    required: false,
                    enabled: true,
                    has_menu: false,
                    align: RowAlign::Centered,
                    units: 1.0,
                });
            }
        }
        LayoutInput {
            host: None,
            view_w,
            avail_h: 400.0,
            scale: 3.0,
            text_scale: 1.0,
            height_pref: 1.0,
            safe_left: 0.0,
            safe_right: 0.0,
            safe_bottom: 0.0,
            page_id: 0,
            idiom: Idiom::Phone,
            deck_plan: DeckPlan::Default,
            rows: 2,
            base_rows: 2,
            reference_columns: 4,
            flags: 0,
            slots,
        }
        .encode()
    }

    /// `release_all` drops the solves of every live handle, other tests' too: a test holding a solved id from resolve to
    /// build holds this, and so does the test that releases, so the release never lands between another's two calls.
    static SOLVES: Mutex<()> = Mutex::new(());

    #[allow(unsafe_code)]
    fn take(buf: &mut MKDBuffer) -> Vec<u8> {
        // SAFETY: `buf` came from `buffer_out` and is read before it is freed.
        let bytes = unsafe { std::slice::from_raw_parts(buf.data, buf.len) }.to_vec();
        // SAFETY: freed once.
        unsafe { mkd_free_buffer(buf) };
        bytes
    }

    #[test]
    #[allow(unsafe_code)]
    fn the_entry_points_check_their_arguments_and_return_the_wire_codes() {
        let h = Handle { cache: Default::default(), theme: LayoutTheme::default() };
        let hp: *const Handle = &h;
        let mut out = MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 };
        let bytes = mli(360.0);
        // SAFETY: valid pointers throughout.
        unsafe {
            assert_eq!(layout_resolve(std::ptr::null::<Handle>(), bytes.as_ptr(), bytes.len(), &mut out), ERR_ARG);
            assert_eq!(layout_resolve(hp, bytes.as_ptr(), bytes.len(), std::ptr::null_mut()), ERR_ARG);
            assert_eq!(layout_resolve(hp, std::ptr::null(), 5, &mut out), ERR_ARG);
            assert_eq!(layout_resolve(hp, bytes.as_ptr(), bytes.len() - 1, &mut out), -34, "a damaged MLI1");
            assert_eq!(out.len, 0, "nothing is handed out on an error");
            assert_eq!(layout_resolve(hp, bytes.as_ptr(), bytes.len(), &mut out), 0);
        }
        let mly_bytes = take(&mut out);
        let layout = mly::decode(&mly_bytes).expect("what the ABI returns decodes");
        assert_eq!(layout.keys.len(), 8);
        let key = &layout.keys[5];
        let (x, y) = (key.cx, key.cy);
        let mut index = -2i32;
        // SAFETY: valid pointers throughout.
        unsafe {
            assert_eq!(layout_hit(hp, layout.layout_id, 0, TARGET_KEYS, 0.0, x, y, &mut index), 0);
            assert_eq!(index, 5);
            assert_eq!(layout_hit(hp, layout.layout_id, 0, TARGET_KEYS, 0.0, -50.0, -50.0, &mut index), 0);
            assert_eq!(index, -1);
            assert_eq!(layout_hit(hp, 99, 0, TARGET_KEYS, 0.0, x, y, &mut index), -30, "an id never handed out is stale");
            assert_eq!(layout_hit(hp, layout.layout_id, 0, 9, 0.0, x, y, &mut index), ERR_ARG);
            assert_eq!(layout_hit(hp, layout.layout_id, 0, TARGET_KEYS, f32::NAN, x, y, &mut index), ERR_ARG);
        }
        // Cells: laid out for the page, then hit and framed at a scroll.
        let request = CellRequest {
            surface: 0,
            text_scale: 0.0,
            cells: vec![CellIn { kind: CellKind::Cand, flags: 0, natural_em: 2.0 }, CellIn { kind: CellKind::Cand, flags: 0, natural_em: 3.0 }],
        }
        .encode();
        // SAFETY: valid pointers throughout.
        unsafe {
            assert_eq!(layout_cells(hp, layout.layout_id, request.as_ptr(), request.len(), &mut out), 0);
        }
        let cells = meowpuut_kdl::layout::mlc::Cells::decode(&take(&mut out), [layout.bar[0], layout.bar[1]]).expect("decodes");
        let mut boxed = MKDLayoutBox::default();
        // SAFETY: valid pointers throughout.
        unsafe {
            assert_eq!(layout_cell_at(hp, cells.cells_id, 1, 10.0, &mut boxed), 0);
            let want = cells.cell_at(1, 10.0).expect("cell 1");
            assert_eq!([boxed.cx, boxed.cy, boxed.w, boxed.h, boxed.angle], want);
            assert_eq!(layout_cell_at(hp, cells.cells_id, 7, 0.0, &mut boxed), ERR_ARG);
            assert_eq!(layout_hit(hp, layout.layout_id, cells.cells_id, TARGET_CELLS, 10.0, want[0], want[1], &mut index), 0);
            assert_eq!(index, 1);
        }
        h.cache.lock().unwrap().release();
        // SAFETY: valid pointers throughout.
        unsafe {
            assert_eq!(layout_hit(hp, layout.layout_id, 0, TARGET_KEYS, 0.0, x, y, &mut index), -30, "released: resolve again");
        }
    }

    /// compile → open → resolve → cells → `mkd_build_thm` draws the very bytes the `.meow` path draws from the same page.
    #[test]
    #[allow(unsafe_code)]
    fn build_thm_draws_what_the_meow_path_draws() {
        use super::super::thm::{mkd_thm_close, mkd_thm_compile, mkd_thm_open};
        let _solves = SOLVES.lock().unwrap_or_else(PoisonError::into_inner);
        use meowpuut_kdl::builder::{build_keyboard, CandidateItem, KeyMetric, KeyRole, LayoutState, ThemeSource};
        use meowpuut_kdl::builtins::builtin_meow_source;
        use meowpuut_kdl::layout::mlc::Cells;
        use meowpuut_script::ParamOverrides;

        let src = builtin_meow_source("current").expect("built-in source");
        let mut thm = MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 };
        let params = b"{}";
        // SAFETY: valid pointers throughout; the THM buffer outlives the handle (closed before it is freed).
        let handle = unsafe {
            assert_eq!(mkd_thm_compile(src.as_ptr(), src.len(), params.as_ptr(), params.len(), &mut thm, std::ptr::null_mut(), std::ptr::null_mut()), 0);
            let mut err = -1;
            let h = mkd_thm_open(thm.data, thm.len, &mut err);
            assert!(!h.is_null() && err == 0, "open: {err}");
            h
        };
        let mut out = MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 };
        let bytes = mli(393.0);
        // SAFETY: valid pointers throughout.
        unsafe { assert_eq!(mkd_layout_resolve(handle, bytes.as_ptr(), bytes.len(), &mut out), 0) };
        let layout = mly::decode(&take(&mut out)).expect("decodes");
        let request = CellRequest {
            surface: 0,
            text_scale: 0.0,
            cells: vec![
                CellIn { kind: CellKind::Cand, flags: 1, natural_em: 2.0 },
                CellIn { kind: CellKind::Cand, flags: 0, natural_em: 1.0 },
                CellIn { kind: CellKind::Status, flags: 0, natural_em: 3.0 },
            ],
        }
        .encode();
        // SAFETY: valid pointers throughout.
        unsafe { assert_eq!(mkd_layout_cells(handle, layout.layout_id, request.as_ptr(), request.len(), &mut out), 0) };
        let cells = Cells::decode(&take(&mut out), [layout.bar[0], layout.bar[1]]).expect("decodes");

        let texts = ["q", "w", "e", "r", "a", "s", "d", "f"];
        let cand = ["喵", "撲", "輸入"];
        let faces: Vec<MKDKeyFace> = texts
            .iter()
            .map(|t| MKDKeyFace { text: t.as_ptr(), text_len: t.len(), hint: std::ptr::null(), hint_len: 0, icon_id: 0, flags: 0, label_pt: 0, reserved0: 0, reserved1: 0 })
            .collect();
        let cell_texts: Vec<MKDCellText> = cand.iter().map(|t| MKDCellText { text: t.as_ptr(), text_len: t.len() }).collect();
        let input = MKDBuildInput {
            struct_size: 96,
            flags: 32,
            layout_id: layout.layout_id,
            cells_id: cells.cells_id,
            env: MKDEnv { daypart: 0, season: 0, weather: 0, temp: 0, battery: 0, power: 0, festival: 0, mode: 0, field_kind: 0, known: 0, reserved: [0; 2] },
            scroll: 0.0,
            clock_ms: 0.0,
            popup_key: 0xFFFF,
            palette_index: 0,
            effects_tier: 1,
            glass_shape_override: 0,
            glyph_scene: 0,
            replay_max_version: 0,
            studio_flags: 0,
            reserved1: 0,
            glyph_distance: 0,
            faces: faces.as_ptr(),
            face_count: faces.len(),
            cell_texts: cell_texts.as_ptr(),
            cell_text_count: cell_texts.len(),
        };
        // SAFETY: valid pointers throughout.
        unsafe {
            assert_eq!(mkd_build_thm(handle, &input, &mut out), 0);
            let mut bad = MKDBuildInput { struct_size: 95, ..input };
            assert_eq!(mkd_build_thm(handle, &bad, &mut MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 }), -33);
            bad = MKDBuildInput { struct_size: 96, layout_id: 12345, ..bad };
            assert_eq!(mkd_build_thm(handle, &bad, &mut MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 }), -30);
        }
        let got = take(&mut out);
        // Cells laid for one page are never drawn on another: the page's id must be the cells' own.
        let other = mli(300.0);
        let mut out2 = MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 };
        // SAFETY: valid pointers throughout.
        unsafe { assert_eq!(mkd_layout_resolve(handle, other.as_ptr(), other.len(), &mut out2), 0) };
        let other_layout = mly::decode(&take(&mut out2)).expect("decodes");
        let crossed = MKDBuildInput { layout_id: other_layout.layout_id, ..MKDBuildInput { ..input } };
        let mut idx = 0;
        // SAFETY: valid pointers throughout.
        unsafe {
            assert_eq!(mkd_build_thm(handle, &crossed, &mut MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 }), -34);
            assert_eq!(mkd_layout_hit(handle, other_layout.layout_id, cells.cells_id, TARGET_CELLS, 0.0, 10.0, 40.0, &mut idx), -34);
        }
        assert!(cells.cells[2].label_pt < cells.cells[0].label_pt, "the status cell's text is smaller");

        // The `.meow` path, with the host's own LayoutState written out by hand from the same page.
        let slots = ["q", "w", "e", "r", "a", "s", "d", "f"];
        let keys: Vec<KeyMetric> = layout
            .keys
            .iter()
            .enumerate()
            .map(|(i, k)| KeyMetric {
                id: format!("r{}c{}", i / 4, i % 4),
                label: slots[i].into(),
                hint: String::new(),
                pinyin_hint: String::new(),
                x: k.cx - k.w / 2.0,
                y: k.cy - k.h / 2.0,
                w: k.w,
                h: k.h,
                corner_radius: k.shape_param,
                row: (i / 4) as u16,
                col: (i % 4) as u16,
                role: KeyRole::Character,
                icon_id: 0,
                has_menu_dot: false,
                dimmed: false,
                label_pt: 0.0,
            })
            .collect();
        let candidates: Vec<CandidateItem> = (0..3)
            .map(|i| {
                let [cx, cy, w, _, _] = cells.cell_at(i, 0.0).expect("cell");
                // The apps' pill: 0.70 × the glass, centred in the cell (not the cell's whole band).
                let pill = (layout.bar[3] * 0.70).round();
                CandidateItem { text: cand[i].into(), x: cx - w / 2.0, y: cy - pill / 2.0, w, h: pill, selected: i == 0, secondary: i == 2 }
            })
            .collect();
        let state = LayoutState {
            view_w: layout.touchable[2],
            view_h: layout.touchable[3],
            scale: 3.0,
            bar_x: layout.bar[0],
            bar_y: layout.bar[1],
            bar_w: layout.bar[2],
            bar_h: layout.bar[3],
            grid_rows: 2,
            grid_cols: 4,
            effects_tier: 1,
            keys,
            candidates,
            chevron_enabled: true,
            // 13 pt for the status cell, 20 for the words (the cells carry the label sizes).
            candidate_label_pt: cells.cells.iter().map(|c| c.label_pt).collect(),
            geometry: Some(std::sync::Arc::new(layout.clone())),
            ..LayoutState::default()
        };
        let want = build_keyboard(ThemeSource::Meow { source: src, params: &ParamOverrides::default() }, &state).expect("meow build");
        assert!(got == want, "mkd_build_thm and the .meow path draw different lists ({} vs {} bytes)", got.len(), want.len());

        // A memory warning lets the solves go: the ids are stale until the page is solved again.
        super::release_all();
        let mut index = 0;
        // SAFETY: valid pointers throughout.
        unsafe {
            assert_eq!(mkd_layout_hit(handle, layout.layout_id, 0, 0, 0.0, 10.0, 100.0, &mut index), -30);
            assert_eq!(mkd_build_thm(handle, &input, &mut out), -30);
            assert_eq!(mkd_layout_resolve(handle, bytes.as_ptr(), bytes.len(), &mut out), 0);
        }
        assert_eq!(mly::decode(&take(&mut out)).expect("decodes").layout_id, layout.layout_id, "the same page solves to the same id");
        // SAFETY: the handle was opened above and is closed once; the THM buffer is freed after it.
        unsafe {
            mkd_thm_close(handle);
            super::super::mkd_free_buffer(&mut thm);
        }
    }

    /// `MKDBuildInput.env` reaches the theme's `env` picks through the C ABI (it was dropped before).
    #[test]
    fn an_env_axis_past_its_range_is_refused_before_it_reaches_the_theme() {
        assert!(MKDEnv::from_bytes([4, 4, 7, 3, 4, 3, 40, 4, 4, 7, 0, 0]).in_range());
        for (axis, bad) in [(0, 5), (1, 5), (2, 8), (3, 4), (4, 5), (5, 4), (7, 5), (8, 0xFF)] {
            let mut b = [0u8; 12];
            b[axis] = bad;
            assert!(!MKDEnv::from_bytes(b).in_range(), "axis byte {axis} = {bad}");
        }
    }

    #[test]
    #[allow(unsafe_code)]
    fn the_build_input_env_selects_the_themes_env_picks() {
        use super::super::thm::{mkd_thm_close, mkd_thm_compile, mkd_thm_open};
        let _solves = SOLVES.lock().unwrap_or_else(PoisonError::into_inner);
        use meowpuut_kdl::builtins::builtin_meow_source;

        let base = builtin_meow_source("current").expect("built-in source");
        let src = format!("{base}\nenv {{\n  daypart night: bar #2F2A26 ink #F4EEE8 / #A89E95\n}}\n");
        let mut thm = MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 };
        // SAFETY: valid pointers throughout; the THM buffer outlives the handle.
        let handle = unsafe {
            assert_eq!(mkd_thm_compile(src.as_ptr(), src.len(), b"{}".as_ptr(), 2, &mut thm, std::ptr::null_mut(), std::ptr::null_mut()), 0);
            let mut err = -1;
            let h = mkd_thm_open(thm.data, thm.len, &mut err);
            assert!(!h.is_null() && err == 0, "open: {err}");
            h
        };
        let bytes = mli(393.0);
        let mut out = MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 };
        // SAFETY: valid pointers throughout.
        unsafe { assert_eq!(mkd_layout_resolve(handle, bytes.as_ptr(), bytes.len(), &mut out), 0) };
        let layout = mly::decode(&take(&mut out)).expect("decodes");
        let texts = ["q", "w", "e", "r", "a", "s", "d", "f"];
        let faces: Vec<MKDKeyFace> = texts
            .iter()
            .map(|t| MKDKeyFace { text: t.as_ptr(), text_len: t.len(), hint: std::ptr::null(), hint_len: 0, icon_id: 0, flags: 0, label_pt: 0, reserved0: 0, reserved1: 0 })
            .collect();
        let build = |daypart: u8| {
            let input = MKDBuildInput {
                struct_size: 96,
                flags: 32,
                layout_id: layout.layout_id,
                cells_id: 0,
                env: MKDEnv { daypart, ..MKDEnv::default() },
                scroll: 0.0,
                clock_ms: 0.0,
                popup_key: 0xFFFF,
                palette_index: 0,
                effects_tier: 1,
                glass_shape_override: 0,
                glyph_scene: 0,
                replay_max_version: 0,
                studio_flags: 0,
                reserved1: 0,
                glyph_distance: 0,
                faces: faces.as_ptr(),
                face_count: faces.len(),
                cell_texts: std::ptr::null(),
                cell_text_count: 0,
            };
            let mut o = MKDBuffer { data: std::ptr::null_mut(), len: 0, cap: 0 };
            // SAFETY: valid pointers throughout.
            unsafe { assert_eq!(mkd_build_thm(handle, &input, &mut o), 0) };
            take(&mut o)
        };
        let (day, night) = (build(2), build(4));
        assert_ne!(day, night, "daypart night wears the night bar");
        assert_eq!(build(0), build(2), "an unknown or another daypart draws the theme as written");
        // SAFETY: closed once; the THM buffer is freed after it.
        unsafe {
            mkd_thm_close(handle);
            super::super::mkd_free_buffer(&mut thm);
        }
    }
}
