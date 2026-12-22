//! The flash meter's shader cache knows an author's shader by its content, not by where its parse sits in memory
//! (c925c3d). Keyed by the parse's address, a replay that parsed the shader again at another address (any allocator that
//! did not hand the freed one back, as Android's often does not) was charged the interpreter again, so a treasure skin
//! that the Mac compiled inside the work budget was refused with E-BUD-001 on the phone. Here the first replay is kept
//! alive while the second parses, so the second parse can never land at the first one's address.

use meowpuut_kdl::builder::{build_keyboard, ThemeSource};
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::raster::Rasterizer;
use meowpuut_script::drawlist::FrameState;
use meowpuut_script::fold::ParamOverrides;

const BASE: &str = "@meow 8.0 for keyboard.theme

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

#[test]
fn a_shader_parsed_again_elsewhere_is_the_same_cache_entry() {
    let shader = "fn deckFx(uv: vec2, time: num) -> vec4 {\n  return vec4(uv.x, uv.y, 0.5 + 0.1 * sin(time * 0.05), 0.5)\n}\ndeckShader { use deckFx }\n";
    let src = format!("{BASE}{shader}");
    let mut phone = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), false);
    idle_bar(&mut phone);
    let mdl = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &phone).expect("builds");
    let cache = std::rc::Rc::default();
    let replay = || {
        let mut r = Rasterizer::new(402.0, 297.0, 0.5, None);
        r.freeze_shaders = true;
        r.block_shaders = true;
        r.shader_cache = std::rc::Rc::clone(&cache);
        r.replay(&mdl, &FrameState::default()).expect("replays");
        r
    };
    let first = replay();
    let second = replay();
    assert!(second.work() < first.work(), "the second replay is charged the shader again: {} vs {}", second.work(), first.work());
    // And the charge is the same whatever else is alive: a third replay costs what the second did.
    let third = replay();
    assert_eq!(third.work(), second.work());
    drop((first, second, third));
}
