//! A skin package on the desktop candidate window (`mp_cand_skin_*`). `tests/skin/soft_gel.mpskinb` is 軟膠 signed with the
//! published test key, for macOS and Windows too.
#![cfg(all(feature = "glyph", feature = "skin-test-keys"))]
#![allow(unsafe_code)]

use std::ffi::{CStr, CString};

use meowpuut_ffi::candidate_skin::*;

const PACKAGE: &[u8] = include_bytes!("skin/soft_gel.mpskinb");

fn open(package: &[u8], client: &str) -> *mut MPCandSkin {
    let client = CString::new(client).unwrap();
    // SAFETY: live for the call.
    unsafe { mp_cand_skin_open(package.as_ptr(), package.len(), client.as_ptr()) }
}

fn look(dark: i32) -> MPCandSkinLook {
    MPCandSkinLook { dark, hour: 12.0, year: 2026, month: 12, day: 20, scale: 2.0 }
}

fn cats(skin: *mut MPCandSkin, act: u32, now: f64) -> (MPCandSkinCats, Vec<u32>) {
    let none = MPCandSkinPicture { width: 0, height: 0, pixels: std::ptr::null(), stretches: 0 };
    let mut out = MPCandSkinCats { picture: none, width: 0.0, height: 0.0, right: 0.0, top: 0.0, wait: 0.0 };
    // SAFETY: a live skin and live locals.
    assert_eq!(unsafe { mp_cand_skin_cats(skin, act, 40.0, &look(0), now, &mut out) }, 1);
    // SAFETY: valid until the next call.
    let pixels = unsafe { std::slice::from_raw_parts(out.picture.pixels, (out.picture.width * out.picture.height) as usize) };
    (out, pixels.to_vec())
}

#[test]
fn a_package_is_checked_before_it_is_worn() {
    let mut changed = PACKAGE.to_vec();
    *changed.last_mut().unwrap() ^= 1;
    assert!(open(&changed, "macos/0.9").is_null(), "changed after signing");
    assert!(open(PACKAGE, "macos/0.8").is_null(), "made for a newer client");
    assert!(open(&PACKAGE[..40], "macos/0.9").is_null(), "cut short");
}

#[test]
fn it_gives_its_name_colours_and_plates() {
    let skin = open(PACKAGE, "windows/0.9");
    assert!(!skin.is_null());
    let mut colors = MPCandSkinColors::default();
    let mut plate = MPCandSkinPicture { width: 0, height: 0, pixels: std::ptr::null(), stretches: 0 };
    // SAFETY: a live skin and live locals.
    unsafe {
        assert_eq!(CStr::from_ptr(mp_cand_skin_name(skin, 0)).to_str(), Ok("軟膠"));
        assert_eq!(CStr::from_ptr(mp_cand_skin_name(skin, 4)).to_str(), Ok("soft_gel"));
        mp_cand_skin_colors(skin, 0, &mut colors);
        assert_eq!((colors.paper, colors.pill_text), (0xF1E8DE, 0x391A10));
        assert_eq!(mp_cand_skin_plate(skin, 1, 62.0, 30.0, &look(0), &mut plate), 1);
        assert_eq!((plate.width, plate.height), (2 * (62 + 24), 2 * (30 + 24)));
        // One small picture of the row serves every width, so a key does not draw it again.
        assert_eq!(mp_cand_skin_plate(skin, 0, 420.0, 44.0, &look(0), &mut plate), 1);
        assert_eq!((plate.stretches, plate.width), (1, 2 * (160 + 24)));
        mp_cand_skin_free(skin);
    }
}

#[test]
fn the_cat_answers_a_key_and_falls_asleep() {
    let skin = open(PACKAGE, "macos/0.9");
    let (place, resting) = cats(skin, 0, 0.0);
    assert!(place.top < 0.0 && place.top + place.height > 0.0, "sits on the row's edge");
    assert!(cats(skin, 1, 100.0).0.wait == 0.0, "a key sets it moving");
    assert!(cats(skin, 0, 500.0).1 != resting, "and it looks down");
    let mut now = 500.0;
    loop {
        let wait = cats(skin, 0, now).0.wait;
        if wait < 0.0 {
            break;
        }
        now += f64::from(wait).max(50.0);
        assert!(now < 60_000.0, "never falls still");
    }
    // SAFETY: freed once.
    unsafe { mp_cand_skin_free(skin) };
}
