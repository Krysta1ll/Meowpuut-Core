//! Mew plan v2.1 §5, C2: Core grows nothing across builds. Under a counting allocator, 1000 builds from THM (every
//! built-in and palette, light and dark, several widths, a user theme with views, 字景 at its clock, handles opened
//! and closed through the C ABI) followed by `mkd_release_bakes` alone leave the live bytes of the
//! building thread exactly where they were. One test per binary: the count is the calling thread's.
#![cfg(feature = "kdl")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use meowpuut_ffi::kdl::mkd_release_bakes;
use meowpuut_ffi::kdl::thm::{mkd_thm_close, mkd_thm_open};
use meowpuut_kdl::builder::{build_keyboard_thm, builtin_thm, compile_thm, thm_model_count, LayoutState, ThmCompileOptions};
use meowpuut_kdl::builtins::BUILTINS;
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm;
use meowpuut_script::fold::ParamOverrides;

struct Counting;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static LIVE: Cell<i64> = const { Cell::new(0) };
    static PEAK: Cell<i64> = const { Cell::new(0) };
}

fn add(delta: i64) {
    // `try_with`: the allocator also runs while thread-locals are torn down.
    let _ = ARMED.try_with(|armed| {
        if armed.get() {
            LIVE.with(|l| l.set(l.get() + delta));
            PEAK.with(|p| p.set(p.get().max(LIVE.with(Cell::get))));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size() as i64);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        add(-(layout.size() as i64));
        unsafe { System.dealloc(p, layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        add(new_size as i64 - layout.size() as i64);
        unsafe { System.realloc(p, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const USER_THEME: &str = include_str!("../../meowpuut-kdl/tests/fixtures/thm/v1.meow");

fn layouts() -> Vec<LayoutState> {
    let mut out = Vec::new();
    for dark in [false, true] {
        for w in [402.0, 440.0, 956.0] {
            let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("capture"), dark);
            idle_bar(&mut l);
            l.view_w = w;
            out.push(l);
        }
    }
    out
}

#[test]
fn a_thousand_builds_from_thm_leave_nothing_behind() {
    let user = compile_thm(USER_THEME, &ParamOverrides::default(), ThmCompileOptions::default()).expect("compiles").bytes;
    let mut thms: Vec<&[u8]> = Vec::new();
    for skin in BUILTINS {
        for p in 0..=5 {
            thms.push(builtin_thm(skin.id, p).expect("built-in"));
        }
    }
    thms.push(&user);
    let layouts = layouts();
    let build = |i: usize| {
        let bytes = thms[i % thms.len()];
        let mut l = layouts[(i / thms.len()) % layouts.len()].clone();
        l.clock_ms = (i % 13) as f32 * 83.0;
        if i % 3 == 0 {
            let mut err = 0;
            let h = unsafe { mkd_thm_open(bytes.as_ptr(), bytes.len(), &mut err) };
            assert!(!h.is_null() && err == 0);
            unsafe { mkd_thm_close(h) };
        }
        let t = thm::open(bytes).expect("opens");
        build_keyboard_thm(&t, &l).expect("builds").mdl.len()
    };
    // Warm every lazily made table once, then let every cache go: the baseline is a keyboard that went away.
    for i in 0..thms.len() * layouts.len() {
        build(i);
    }
    mkd_release_bakes();

    ARMED.with(|a| a.set(true));
    let mut drawn = 0usize;
    for i in 0..1000 {
        drawn += build(i);
        assert!(thm_model_count() <= 1 + 4, "THM caches past their caps at build {i}");
    }
    mkd_release_bakes();
    ARMED.with(|a| a.set(false));

    let live = LIVE.with(Cell::get);
    let peak = PEAK.with(Cell::get);
    assert!(drawn > 0);
    assert_eq!(thm_model_count(), 0, "a release lets every THM model and view bake go");
    assert_eq!(live, 0, "live bytes after 1000 builds and a release: {live} (peak {peak})");
}
