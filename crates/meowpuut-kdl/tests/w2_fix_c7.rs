//! Wave-2 review of C7 (batch 3): a schema 1 `MODL` still reads (the fields C6 and C7a put after `font` are not in it),
//! `spatial` takes numbers only inside the ranges the renderer holds and in the units it names, and what the legacy
//! exporter writes for `spatial` is still read.

use meowpuut_kdl::builder::{build_keyboard, build_keyboard_thm, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm;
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

fn phone(dark: bool) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), dark);
    idle_bar(&mut l);
    l
}

fn spatial(words: &str) -> Result<Vec<u8>, String> {
    let src = format!("{BASE}\nkeycap {{\n  spatial: {words}\n}}\n");
    build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone(false)).map_err(|e| format!("{e:?}"))
}

fn plain() -> Vec<u8> {
    build_keyboard(ThemeSource::Meow { source: BASE, params: &ParamOverrides::default() }, &phone(false)).expect("builds")
}

#[test]
fn a_schema_1_section_reads_and_draws() {
    // The frozen N-1 fixture: its MODL body ends at `font`, written by the C2 Core. C6's and C7a's fields come after it
    // in this Core's body, so they are read only from a schema 2 section.
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/thm/v1.thm")).expect("the v1 fixture");
    let t = thm::open(&bytes).expect("a schema 1 THM opens");
    build_keyboard_thm(&t, &phone(false)).expect("and draws");
}

#[test]
fn spatial_numbers_are_finite_in_range_and_in_their_own_unit() {
    for bad in ["jitter NaN", "jitter inf", "jitter -1", "jitter 1.9deg", "jitter 3rad", "jitter 1deg r NaN", "jitter 1deg r 1e9pt", "r 3.5pt", "r -1pt", "r infpt", "jitter 1fathom"] {
        assert!(spatial(bad).is_err(), "`spatial: {bad}` must be a line error, not a quiet 0");
    }
    // 0.01 rad is 0.57°: it turns the keys, where 0.01° (under what the renderer draws) does not.
    let base = plain();
    let rad = spatial("jitter 0.01rad").expect("builds");
    assert_ne!(rad, base, "0.01rad turns the keys");
    assert_ne!(rad, spatial("jitter 0.01deg").expect("builds"), "rad is not read as degrees");
    assert_eq!(spatial("jitter 1.2").expect("builds"), spatial("jitter 1.2deg").expect("builds"), "a bare angle is degrees");
    spatial("jitter 1.8deg r 3pt").expect("the limits themselves");
}

#[test]
fn what_the_legacy_exporter_writes_for_spatial_is_still_read() {
    let base = plain();
    // `{jitterRadius: 0.75}` alone, `{gradientMode: vertical}` with no colours: both reached the new grammar and failed.
    let r_alone = spatial("r 0.75pt").expect("`r` stands alone");
    assert_ne!(r_alone, base, "the radius jitter draws");
    spatial("gradient vertical 65%").expect("a gradient without a colour list");
    // The legacy parser's other spellings.
    assert_eq!(spatial("radius 0.75pt").expect("builds"), r_alone);
    assert_eq!(spatial("jitterRadius 0.75pt").expect("builds"), r_alone);
    assert_eq!(spatial("handDrawn inkBleed").expect("builds"), spatial("hand inkBleed").expect("builds"));
    // And the form with both stays what it was.
    assert_eq!(spatial("jitter 1deg r 0.75pt").expect("builds"), spatial("r 0.75pt jitter 1deg").expect("builds"));
}
