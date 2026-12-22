//! A key view is built or refused alike on every screen a keyboard is shown on (`common/screens.rs`): what it may draw
//! follows the size of its key. The skins of a release go through the same screens in `examples/skin_screens.rs`.

#[path = "common/screens.rs"]
mod screens;

use meowpuut_kdl::builder::{build_keyboard, BuildError, ThemeSource};
use meowpuut_script::fold::ParamOverrides;
use meowpuut_script::Code;

/// The widest keys of a page: there is one of these on every page.
const WIDE: &str = "thisKey.name == \"panel\" || thisKey.name == \"space\"";
/// The small ones beside them.
const SMALL: &str = "thisKey.role == 1";

/// A theme whose `on` keys are `layers` thick, with a trim of `parts` small ones.
fn theme(on: &str, layers: u32, parts: u32) -> String {
    format!("@meow 8.0 for keyboard.theme

surface {{
  material: enamel 72%
  glass: cloud soft
}}

palette light {{
  deck: #EFE6DE -> #E3D9D0 @ 180deg
  bar: #F4EEE8 ink #2B2520 / #7A7068
  pill: #3E6B68 -> #2E5250 text #FFFFFF
  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68
}}

view keycap {{
  if {on} {{
    for i in 0..{layers} {{ draw.rect(thisKey.x, thisKey.y, thisKey.w, thisKey.h, #3E6B6808) }}
    for i in 0..{parts} {{ draw.rect(thisKey.x + i * 2, thisKey.y, 1, 1, #3E6B68) }}
  }}
}}
")
}

fn refused(on: &str, layers: u32, parts: u32) -> (usize, Vec<String>) {
    let (theme, params) = (theme(on, layers, parts), ParamOverrides::default());
    let cases = screens::cases(None, [6.0, 11.0, 6.0]);
    let all = cases.len();
    let refused = cases.iter().filter_map(|c| match build_keyboard(ThemeSource::Meow { source: &theme, params: &params }, &c.layout) {
        Ok(_) => None,
        Err(BuildError::Script(r)) if r.diagnostics.iter().all(|d| d.code == Code::EBud004) => Some(c.name.clone()),
        Err(e) => panic!("{}: {e:?}", c.name),
    });
    (all, refused.collect())
}

#[test]
fn a_key_of_many_layers_is_built_on_every_screen() {
    for on in [WIDE, SMALL] {
        let (_, refused) = refused(on, 14, 40);
        assert!(refused.is_empty(), "{on}: {} refused, as {:?}", refused.len(), &refused[..refused.len().min(5)]);
    }
}

/// 120 draws, within the ops a key may have: what stops them is their area.
#[test]
fn a_key_drawn_over_and_over_is_refused_on_every_screen() {
    for on in [WIDE, SMALL] {
        let (all, refused) = refused(on, 120, 0);
        assert_eq!(refused.len(), all, "{on}");
    }
}
