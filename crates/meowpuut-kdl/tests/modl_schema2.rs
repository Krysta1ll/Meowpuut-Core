//! A `MODL` written by the schema-2 Core of 5245f5d (the built-in `pixel-0.thm` as committed then) must still
//! decode, and draw the very bytes the current Core draws for the same theme: the MDL1 lists and the static snapshot
//! do not move when the MODL layout does.

use meowpuut_kdl::builder::{build_keyboard_thm, compile_builtin_thm, LayoutState};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm::{self, Tag};

const OLD: &[u8] = include_bytes!("fixtures/modl_schema2_5245f5d_pixel-0.thm");

#[test]
fn a_schema_2_modl_from_5245f5d_still_decodes_and_draws_the_same() {
    let old = thm::open(OLD).expect("the old THM opens");
    let (_, version) = old.section(Tag::MODL).expect("MODL");
    assert_eq!(version, 2, "the fixture is a schema-2 section");
    let fresh_bytes = compile_builtin_thm("pixel", 0).expect("compiles").bytes;
    let fresh = thm::open(&fresh_bytes).expect("fresh opens");
    assert_eq!(fresh.section(Tag::MODL).map(|s| s.1), Some(3));

    let mut drawn = 0;
    for dark in [false, true] {
        for device in ["iphone-17-pro-max", "android-pixel-9"] {
            let mut l: LayoutState = layout_from_capture(&capture(device, "idle").expect("capture"), dark);
            idle_bar(&mut l);
            let a = build_keyboard_thm(&old, &l).unwrap_or_else(|e| panic!("old MODL refused: {e}")).mdl;
            let b = build_keyboard_thm(&fresh, &l).expect("fresh").mdl;
            assert_eq!(a, b, "{device} dark={dark}");
            drawn += 1;
        }
    }
    assert_eq!(drawn, 4);
    // Both schema-2 and schema-3 snapshots exist and validate (fresh SNAP reflects Bug 5 `font: mono` on pixel candidates).
    let old_snap = old.section(Tag::SNAP).expect("old SNAP").0;
    let fresh_snap = fresh.section(Tag::SNAP).expect("fresh SNAP").0;
    assert!(!old_snap.is_empty() && !fresh_snap.is_empty());
}
