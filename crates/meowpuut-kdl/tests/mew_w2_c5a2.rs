//! Wave-2 batch-3 review of C5A: a THM build whose views are version 3 (they reach the emitter as live views), the
//! per-key views a THM does not carry, and what makes a theme's views depend on the layout's keys.

use meowpuut_kdl::builder::{build_keyboard_thm, compile_thm, has_keycap_view, ThmCompileError, ThmCompileOptions};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm;
use meowpuut_script::drawlist::{OpIter, OP_ANIM_KEY, OP_RECT};
use meowpuut_script::fold::ParamOverrides;

const BASE: &str = "@meow 8.0 for keyboard.theme

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}

palette dark {
  deck: #26221F -> #1D1A18 @ 180deg
  bar: #2F2A26 ink #F4EEE8 / #A89E95
  pill: #6E9C98 -> #4F7C78 text #FFFFFF
  keys: #3A342F util #2F2A26 text #F4EEE8 border #4A433D accent #6E9C98
}
";

fn phone() -> meowpuut_kdl::builder::LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
    idle_bar(&mut l);
    l
}

/// blocker: press particles with a version-3 backdrop view made `compile_thm` panic on `check_v3_anim_key`; it is the
/// snapshot's refusal (`SnapshotVersion`) now, and the same list built at run time is a valid version 3 with no bits.
#[test]
fn a_v3_view_with_press_particles_is_a_refusal_not_a_panic() {
    for view in ["view backdrop", "view overlay"] {
        let src = format!("{BASE}keycap {{\n  style: shape rrect r 8pt opacity 100% shadow 0% border 0pt press tint\n}}\neffects {{\n  particles: petal density 1.0x\n}}\n{view} {{\n  draw.push()\n  draw.ambient(\"scroll\")\n  draw.rect(0, 0, 4, 4, #FF0000)\n  draw.pop()\n}}\n");
        match compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()) {
            Err(ThmCompileError::SnapshotVersion(3)) => {}
            other => panic!("{view}: expected SnapshotVersion(3), got {:?}", other.map(|c| c.bytes.len())),
        }
    }
}

#[test]
fn a_view_that_turns_v3_only_in_a_wide_box_builds_without_a_panic() {
    // v2 in the snapshot box, version 3 in a landscape box: the extension's build must not panic either
    let src = format!("{BASE}effects {{\n  particles: petal density 1.0x\n}}\nview backdrop {{\n  if box.w > 500 {{\n    draw.push()\n    draw.ambient(\"scroll\")\n    draw.rect(0, 0, 4, 4, #FF0000)\n    draw.pop()\n  }}\n}}\n");
    let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).expect("the snapshot box is v2");
    let t = thm::open(&c.bytes).expect("opens");
    let mut wide = phone();
    wide.view_w = 700.0;
    let built = build_keyboard_thm(&t, &wide).expect("builds").mdl;
    assert_eq!(u16::from_le_bytes([built[4], built[5]]), 3);
    let (_, iter) = OpIter::new_checked(&built, 1 << 20, u16::MAX).expect("valid");
    assert!(iter.filter(|o| o.opcode == OP_ANIM_KEY).all(|o| o.flags == 0));
}

/// major: a THM carries no per-key views; it says so rather than drop them quietly.
#[test]
fn a_keycap_view_is_reported_undrawn_by_a_thm() {
    let src = format!("{BASE}view keycap {{\n  draw.rect(thisKey.x, thisKey.y, 4, 4, #FF0000)\n}}\n");
    let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).expect("compiles");
    assert!(c.undrawn.iter().any(|u| u.block == "view" && u.line == "keycap"), "{:?}", c.undrawn);
}

/// minor: the lexer takes `\r` and NBSP between the two words; so must the check that keys the bake.
#[test]
fn the_keycap_view_check_takes_what_the_lexer_takes() {
    assert!(has_keycap_view("view\u{a0}keycap {\n}\n"));
    assert!(has_keycap_view("view\rkeycap {\n}\n"));
    assert!(!has_keycap_view("view\nkeycap\n"));
}

/// minor: a backdrop that reads `thisKey.count` is drawn for the keys at hand in a THM, not precompiled for none.
#[test]
fn a_thm_view_that_reads_the_keys_follows_the_layout() {
    let src = format!("{BASE}view backdrop {{\n  for i in 0..min(thisKey.count, 64) {{\n    draw.rect(i * 4, 0, 2, 2, #FF0000)\n  }}\n}}\n");
    let c = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()).expect("compiles");
    let t = thm::open(&c.bytes).expect("opens");
    let reds = |l: &meowpuut_kdl::builder::LayoutState| {
        let mdl = build_keyboard_thm(&t, l).expect("builds").mdl;
        let (_, iter) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).expect("valid");
        iter.filter(|o| o.opcode == OP_RECT && u32::from_le_bytes(o.payload[16..20].try_into().unwrap()) == 0xFF00_00FF).count()
    };
    let full = phone();
    let mut fewer = phone();
    fewer.keys.truncate(10);
    assert_eq!(reds(&full), full.keys.len());
    assert_eq!(reds(&fewer), 10, "the same box, other keys: not the first layout's views");
}

/// batch 4: a `view keycap` (or any `thisKey`) must not switch the compile-time flicker gate off for the views.
#[test]
fn the_flicker_gate_still_judges_a_theme_with_a_keycap_view() {
    let flashing = "view backdrop {\n  draw.push()\n  draw.ambient(\"pulse\", {speed: 60})\n  draw.rect(0, 0, 40, 40, #FF0000)\n  draw.pop()\n}\n";
    let keycap = "view keycap {\n  draw.rect(thisKey.x, thisKey.y, 4, 4, #00FF00)\n}\n";
    let gate = |extra: &str| match compile_thm(&format!("{BASE}{flashing}{extra}"), &ParamOverrides::default(), ThmCompileOptions::default()) {
        Err(ThmCompileError::Gate(_)) => true,
        Ok(_) => false,
        Err(e) => panic!("unexpected {e:?}"),
    };
    assert!(gate(""), "the plain theme is refused");
    assert!(gate(keycap), "an unrelated keycap view does not lift the gate");
    // a backdrop that reads the keys is gated too, whatever count the loop runs for
    let reading = "view backdrop {\n  for i in 0..min(thisKey.count, 64) {\n    draw.push()\n    draw.ambient(\"pulse\", {speed: 60})\n    draw.rect(i * 4, 0, 2, 2, #FF0000)\n    draw.pop()\n  }\n}\n";
    match compile_thm(&format!("{BASE}{reading}"), &ParamOverrides::default(), ThmCompileOptions::default()) {
        Err(ThmCompileError::Gate(_)) => {}
        other => panic!("a key-reading backdrop must be gated, got {:?}", other.map(|c| c.bytes.len())),
    }
}

/// batch 5: the author's own text cannot move the gate. A commented `view keycap {` ahead of a key-reading, flashing
/// backdrop, and a brace inside a string of a real keycap view, both still end in a gate refusal.
#[test]
fn comments_and_strings_do_not_slip_a_flashing_backdrop_past_the_gate() {
    let reading = "view backdrop {\n  for i in 0..min(thisKey.count, 64) {\n    draw.push()\n    draw.ambient(\"pulse\", {speed: 60})\n    draw.rect(i * 4, 0, 2, 2, #FF0000)\n    draw.pop()\n  }\n}\n";
    let commented = format!("{BASE}// view keycap {{\n{reading}");
    let braced = format!("{BASE}view keycap {{\n  draw.text(\"{{\", 0, 0)\n  draw.rect(thisKey.x, thisKey.y, 4, 4, #00FF00)\n}}\n{reading}");
    for (name, src) in [("a commented head", commented), ("a brace in a string", braced)] {
        match compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default()) {
            Err(ThmCompileError::Gate(_)) => {}
            other => panic!("{name}: expected the flicker gate, got {:?}", other.map(|c| c.bytes.len())),
        }
    }
}
