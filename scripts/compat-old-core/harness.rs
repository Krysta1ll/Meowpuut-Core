//! Compat harness for scripts/compat-old-core.sh (not a test of this tree: the script copies it into a checkout's
//! `crates/meowpuut-ffi/tests/` and runs it there with `--features kdl`). Written against the C ABI both the old and
//! the new Core export, so the same file builds on the iOS 1.6.0 pin and on today's Core.
//!
//! It compiles `MEW_COMPAT_FIXTURE` with `mkd_thm_compile`, opens it with `mkd_thm_open`, solves the 4-row letters
//! page (pages 0 and 1) with `mkd_layout_resolve`, lays out three candidates with `mkd_layout_cells` and asks
//! `mkd_layout_hit` at every key's centre. The baseline is the same fixture with every `//@mew ` line deleted.
//!
//! - `MEW_COMPAT_MODE=old` (a Core without the host grid, `MLI1` as 1.6.0 sends it): the fixture solves exactly as the
//!   baseline (keys, styles, bar, deck), so no key moves, and every key answers at its centre.
//! - `MEW_COMPAT_MODE=new` (`MLI1` with the host grid, flags bit7): the `//@mew` rules apply on page 0 (key 0.0 placed
//!   and turned, key 0.3's legend hidden, the bar moved) and on no other page; every other key keeps the host's frame
//!   exactly, and every key answers at its centre.
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

#[path = "../../meowpuut-kdl/tests/common/layout_pages.rs"]
mod layout_pages;

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use meowpuut_ffi::kdl::{mkd_free_buffer, MKDBuffer};
use meowpuut_kdl::layout::mlc::Cells;
use meowpuut_kdl::layout::{mly, Layout};

extern "C" {
    fn mkd_thm_compile(src: *const u8, src_len: usize, params: *const u8, params_len: usize, out: *mut MKDBuffer, diag: *mut *mut u8, diag_len: *mut usize) -> i32;
    fn mkd_thm_open(thm: *const u8, len: usize, err: *mut i32) -> *mut c_void;
    fn mkd_thm_close(h: *mut c_void);
    fn mkd_layout_resolve(h: *mut c_void, mli: *const u8, mli_len: usize, out: *mut MKDBuffer) -> i32;
    fn mkd_layout_cells(h: *mut c_void, layout_id: u64, mlc: *const u8, mlc_len: usize, out: *mut MKDBuffer) -> i32;
    fn mkd_layout_hit(h: *mut c_void, layout_id: u64, cells_id: u64, target: u8, scroll: f32, x: f32, y: f32, out: *mut i32) -> i32;
}

/// `MKDBuffer`'s C layout (`include/meowpuut.h`).
#[repr(C)]
struct RawBuffer {
    data: *const u8,
    len: usize,
    cap: usize,
}

fn take(mut b: MKDBuffer) -> Vec<u8> {
    let raw = unsafe { std::ptr::read(std::ptr::addr_of!(b).cast::<RawBuffer>()) };
    assert!(raw.cap >= raw.len);
    let out = unsafe { std::slice::from_raw_parts(raw.data, raw.len) }.to_vec();
    unsafe { mkd_free_buffer(&mut b) };
    out
}

fn empty() -> MKDBuffer {
    unsafe { std::mem::zeroed() }
}

/// An opened theme; `bytes` outlives the handle.
struct Thm {
    h: *mut c_void,
    _bytes: Vec<u8>,
}

impl Drop for Thm {
    fn drop(&mut self) {
        unsafe { mkd_thm_close(self.h) };
    }
}

impl Thm {
    fn compile(src: &str) -> Thm {
        let mut out = empty();
        let (mut diag, mut diag_len) = (null_mut(), 0usize);
        let rc = unsafe { mkd_thm_compile(src.as_ptr(), src.len(), null(), 0, &mut out, &mut diag, &mut diag_len) };
        let why = if diag.is_null() { String::new() } else { String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(diag, diag_len) }).into_owned() };
        assert_eq!(rc, 0, "mkd_thm_compile refused the theme: {why}");
        let bytes = take(out);
        let mut err = 0;
        let h = unsafe { mkd_thm_open(bytes.as_ptr(), bytes.len(), &mut err) };
        assert!(!h.is_null() && err == 0, "mkd_thm_open: {err}");
        Thm { h, _bytes: bytes }
    }

    fn resolve(&self, mli: &[u8]) -> Layout {
        let mut out = empty();
        let rc = unsafe { mkd_layout_resolve(self.h, mli.as_ptr(), mli.len(), &mut out) };
        assert_eq!(rc, 0, "mkd_layout_resolve");
        mly::decode(&take(out)).expect("MLY1")
    }

    fn cells(&self, l: &Layout) -> Cells {
        // The bytes by hand (LAYOUT.md §3.3): today's `CellRequest` has `text_scale` where the old one had a reserved
        // word, and 0 there reads the same on both. Three unselected candidates, 2 em each, on the bar.
        let mut req = b"MLC1".to_vec();
        for v in [1u16, 24] {
            req.extend_from_slice(&v.to_le_bytes());
        }
        req.extend_from_slice(&48u32.to_le_bytes());
        for v in [3u16, 8, 0, 0] {
            req.extend_from_slice(&v.to_le_bytes());
        }
        req.extend_from_slice(&0u32.to_le_bytes());
        for _ in 0..3 {
            req.extend_from_slice(&[0, 0, 0, 0]);
            req.extend_from_slice(&2.0f32.to_le_bytes());
        }
        let mut out = empty();
        let rc = unsafe { mkd_layout_cells(self.h, l.layout_id, req.as_ptr(), req.len(), &mut out) };
        assert_eq!(rc, 0, "mkd_layout_cells");
        Cells::decode(&take(out), [l.bar[0], l.bar[1]]).expect("MLC1")
    }

    /// Every key answers `mkd_layout_hit` at its own centre.
    fn every_key_hits_at_its_centre(&self, l: &Layout, what: &str) {
        for (i, k) in l.keys.iter().enumerate() {
            let mut at = -2;
            let rc = unsafe { mkd_layout_hit(self.h, l.layout_id, 0, 0, 0.0, k.cx, k.cy, &mut at) };
            assert_eq!(rc, 0, "mkd_layout_hit");
            assert_eq!(at, i as i32, "{what}: the centre of key {i} ({}, {}) hits {at}", k.cx, k.cy);
        }
    }
}

/// The solve with the id zeroed: two handles never share an id.
fn shape(l: &Layout) -> Layout {
    Layout { layout_id: 0, ..l.clone() }
}

/// `mli` with the host grid table (`MLI1.flags` bit7, LAYOUT.md §3.1) of `plain`'s keys, each frame inset 1 pt on both
/// sides so the solve can only match it by taking the host's frames.
fn with_host_grid(mli: &[u8], plain: &Layout) -> (Vec<u8>, Vec<[f32; 4]>) {
    let mut b = mli.to_vec();
    b[55] |= 0x80;
    let frames: Vec<[f32; 4]> = plain.keys.iter().map(|k| [k.cx - k.w / 2.0 + 1.0, k.cy - k.h / 2.0, k.w - 2.0, k.h]).collect();
    for v in plain.deck.iter().chain(&plain.bar) {
        b.extend_from_slice(&v.to_le_bytes());
    }
    for (f, k) in frames.iter().zip(&plain.keys) {
        for v in f.iter().chain(&k.aabb) {
            b.extend_from_slice(&v.to_le_bytes());
        }
    }
    let len = b.len() as u32;
    b[8..12].copy_from_slice(&len.to_le_bytes());
    (b, frames)
}

#[test]
fn a_studio_save_compiles_and_keeps_every_key_where_the_host_has_it() {
    let path = std::env::var("MEW_COMPAT_FIXTURE").expect("MEW_COMPAT_FIXTURE");
    let mode = std::env::var("MEW_COMPAT_MODE").expect("MEW_COMPAT_MODE");
    let src = std::fs::read_to_string(&path).expect("fixture");
    assert!(src.contains("//@mew for page 0 {"), "the fixture lost its live-comment block");
    let base_src: String = src.lines().filter(|l| !l.trim_start().starts_with("//@mew ")).map(|l| format!("{l}\n")).collect();
    let thm = Thm::compile(&src);
    let base = Thm::compile(&base_src);
    println!("[{mode}] mkd_thm_compile + mkd_thm_open: ok");

    for page_id in [0u16, 1] {
        let input = meowpuut_kdl::layout::LayoutInput { page_id, ..layout_pages::page("pinyin") };
        assert_eq!(input.rows, 4);
        let slot = |r: u8, c: u8| input.slots.iter().position(|s| (s.row, s.col) == (r, c)).expect("slot");
        let (k00, k03) = (slot(0, 0), slot(0, 3));
        let plain_mli = input.encode();
        let (l, b) = if mode == "old" {
            (thm.resolve(&plain_mli), base.resolve(&plain_mli))
        } else {
            let (mli, frames) = with_host_grid(&plain_mli, &base.resolve(&plain_mli));
            let (l, b) = (thm.resolve(&mli), base.resolve(&mli));
            assert_eq!(l.flags & 2, 0, "page {page_id}: fell back to the plain grid");
            for (i, (k, f)) in l.keys.iter().zip(&frames).enumerate() {
                let host = (f[0] + f[2] / 2.0, f[1] + f[3] / 2.0, f[2], f[3], 0.0);
                if page_id == 0 && i == k00 {
                    assert_ne!((k.cx, k.cy, k.w, k.h, k.angle), host, "page 0: the placed key stayed on the host's frame");
                } else {
                    assert_eq!((k.cx, k.cy, k.w, k.h, k.angle), host, "page {page_id}: key {i} left the host's frame");
                }
            }
            (l, b)
        };
        assert_eq!(l.keys.len(), input.slots.len());
        thm.every_key_hits_at_its_centre(&l, &format!("[{mode}] page {page_id}"));

        // The key's legend scale in 1/256 (`None`: no style of its own, the theme's legend).
        let legend = |l: &Layout, i: usize| l.styles.get(usize::from(l.keys[i].style)).map(|s| s.legend_q8);
        let (c, cb) = (thm.cells(&l), base.cells(&b));
        // `cell n=1: place …` and `cell first: rect` are plain lines: every Core applies them.
        assert_eq!(c.cells[0].flags & 1, 1, "page {page_id}: cell 1 is not pinned");
        assert_eq!((c.cells[0].flags & 1, c.cells[0].shape), (cb.cells[0].flags & 1, cb.cells[0].shape));
        let k = l.keys[k00];
        match (mode.as_str(), page_id) {
            ("old", _) => {
                assert_eq!(shape(&l), shape(&b), "page {page_id}: a `//@mew` line changed the solve");
                assert!(l.keys.iter().all(|k| k.angle == 0.0));
                println!(
                    "[old] page {page_id}: {} keys == baseline (no //@mew), all hit at their centres; key 0.0 at ({:.2}, {:.2}) {:.2}x{:.2} angle 0; key 0.3 legend_q8 {:?}; bar {:?}; cell 1 pinned, shape {}",
                    l.keys.len(), k.cx, k.cy, k.w, k.h, legend(&l, k03), l.bar, c.cells[0].shape
                );
            }
            (_, 0) => {
                let [dx, dy, dw, dh] = l.deck;
                let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
                assert!(near(k.cx, dx + dw * 0.055) && near(k.cy, dy + dh * 0.13), "key 0.0 centre ({}, {})", k.cx, k.cy);
                assert!(near(k.w, dw * 0.07) && near(k.h, dh * 0.18), "key 0.0 size {}x{}", k.w, k.h);
                assert!((k.angle - 20f32.to_radians()).abs() < 1e-6 && k.z == 1);
                assert_eq!(legend(&l, k03), Some(0), "key 0.3 kept its legend");
                assert_ne!(legend(&b, k03), Some(0));
                assert_ne!(l.bar, b.bar, "the `//@mew bar:` line did not move the bar");
                println!(
                    "[new] page 0: {} other keys == host frames; key 0.0 placed at ({:.2}, {:.2}) {:.2}x{:.2} rot 20 z 1; key 0.3 legend_q8 0 (baseline {:?}); bar {:?} (baseline {:?}); all hit at their centres; cell 1 pinned, shape {}",
                    l.keys.len() - 1, k.cx, k.cy, k.w, k.h, legend(&b, k03), l.bar, b.bar, c.cells[0].shape
                );
            }
            _ => {
                assert_eq!(legend(&l, k03), legend(&b, k03), "page {page_id}: a page-0 rule reached it");
                assert!(l.keys.iter().all(|k| k.angle == 0.0));
                println!("[new] page {page_id}: all {} keys == host frames (the page-0 block stays on page 0); all hit at their centres", l.keys.len());
            }
        }
    }
}
