//! A keyboard laid out in whole cells by a pack's own numbers (`mew.cells`; `meowpuut_kdl::layout::cells`).

use meowpuut_kdl::layout::cells::Cells;

use super::{slice_in, str_in, ERR_ARG, ERR_CAPACITY};

/// `spec` as the pack's manifest has it; `ask` and the answer are `Cells::lay_numbers`'. `None` when either is unsound.
pub(crate) fn cells_lay(spec: &[u8], ask: &[f32]) -> Option<Vec<f32>> {
    Cells::parse(&serde_json::from_slice(spec).ok()?).ok()?.lay_numbers(ask)
}

/// Lays the keys of one page out on cells. Returns how many floats it wrote, `ERR_ARG` for a spec or a request that is not
/// sound (the host lays its own keys then), `ERR_CAPACITY` when `out` is too short.
///
/// # Safety
/// `spec`, `ask` and `out` point to as many bytes and floats as their lengths say; `out` overlaps neither.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_cells_lay(spec: *const u8, spec_len: usize, ask: *const f32, ask_len: usize, out: *mut f32, out_cap: usize) -> i32 {
    // SAFETY: the caller's contract.
    let (Some(spec), Some(ask)) = (unsafe { slice_in(spec, spec_len) }, unsafe { slice_in(ask, ask_len) }) else { return ERR_ARG };
    let Some(laid) = cells_lay(spec, ask).filter(|_| !out.is_null()) else { return ERR_ARG };
    if laid.len() > out_cap {
        return ERR_CAPACITY;
    }
    // SAFETY: `out` holds `out_cap` writable floats, which is enough.
    unsafe { std::ptr::copy_nonoverlapping(laid.as_ptr(), out, laid.len()) };
    laid.len() as i32
}

/// Cells `text` takes as a candidate under `legend: cells`, `ERR_ARG` when it is not UTF-8.
///
/// # Safety
/// `text` points to `len` readable bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_cells_word(text: *const u8, len: usize) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { str_in(text, len) }.map_or(ERR_ARG, meowpuut_kdl::builder::cells::word_cells)
}
