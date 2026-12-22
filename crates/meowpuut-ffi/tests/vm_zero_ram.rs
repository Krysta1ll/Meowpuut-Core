//! Owner rule (2026-12-06): the canvas's raised limits cost no memory until a VM is created, and
//! destroying the VM gives every byte back. A counting allocator measures both on the calling
//! thread. One test per binary.
#![cfg(feature = "script-vm")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use meowpuut_script::host::HostId;
use meowpuut_script::mbc::verify::Policy;
use meowpuut_script::mbc::vm::{Vm, VmEvent};
use meowpuut_script::{compile_mbc, limits, zj, ParamOverrides};

struct Counting;

thread_local! {
    static LIVE: Cell<i64> = const { Cell::new(0) };
}

fn add(delta: i64) {
    // `try_with`: the allocator also runs while thread-locals are torn down.
    let _ = LIVE.try_with(|l| l.set(l.get() + delta));
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        add(layout.size() as i64);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        add(-(layout.size() as i64));
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        add(new_size as i64 - layout.size() as i64);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn live() -> i64 {
    LIVE.with(Cell::get)
}

const SHOWCASE: &str = r#"@meow 8.0 for keyboard.canvas
cart {
  needs: draw
}
sprite carton 20x2 [#2B2725, zj.fur, zj.cream, kit.ink] {
  12341234123412341234
  43214321432143214321
}
state {
  n: num = 0
}
on tick { state.n += 1 }
view {
  draw.clear(zj.paper)
  draw.glyphRow("grass", 0, 150, 40, {seed: state.n})
  draw.zjCat("mimimo", "sit", "happy", 160, 80)
  draw.zjStamp("fish", 40, 40)
  draw.sprite(carton, 100, 100, {scale: 2})
}
"#;

#[test]
fn the_raised_limits_cost_nothing_until_a_vm_exists_and_all_of_it_comes_back() {
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    // Compiling happens in the app at import, not in the keyboard.
    let mbc = compile_mbc(SHOWCASE, &policy, &ParamOverrides::default())
        .unwrap_or_else(|r| panic!("{:?}", r.diagnostics))
        .value;

    // No VM: reading the new tables and limits allocates nothing (they are rodata, not heap).
    let before = live();
    let caps = limits::sprite_caps(HostId::KeyboardCanvas);
    let fur = zj::colour("fur");
    let pools = zj::POOLS.len();
    let glyph = zj::row_glyph("grass", 1, 2, 3, 1);
    assert_eq!(live() - before, 0, "touching the canvas tables without a VM allocated");
    assert!(caps.fixed_colors && fur.is_some() && pools > 0 && glyph.0 != '\0');

    // A VM that draws every new call, then destroyed: back to the same byte.
    let before = live();
    {
        let mut vm = Vm::new(&mbc, &policy, 7).expect("vm");
        for _ in 0..90 {
            vm.step(VmEvent::Tick).expect("tick");
            vm.render_view(0).expect("view");
        }
        assert!(live() > before, "the VM holds its buffers while it lives");
    }
    assert_eq!(live() - before, 0, "destroying the VM left bytes behind");
}
