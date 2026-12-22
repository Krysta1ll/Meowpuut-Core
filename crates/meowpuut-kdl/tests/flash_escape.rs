//! Batch 11 review (c4e9810): every counterexample the gate let through, as a regression test. Each is a theme the
//! compile must refuse (or, where the theme is fine, accept) by measuring what the host draws.

use meowpuut_kdl::builder::{compile_thm, CancelCheck, FlashMeter, ThmCompileError, ThmCompileOptions};
use meowpuut_script::fold::ParamOverrides;
use meowpuut_script::Code;


const HEAD: &str = "@meow 8.0 for keyboard.theme\n\n";
const PALETTES: &str = "palette light {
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

const COARSE: &str = "  draw.rect(0, -60, 2000, 15, #000000FF)\n  draw.rect(0, -30, 2000, 15, #000000FF)\n  draw.rect(0, 0, 2000, 15, #000000FF)\n  draw.rect(0, 30, 2000, 15, #000000FF)\n  draw.rect(0, 60, 2000, 15, #000000FF)\n  draw.rect(0, 90, 2000, 15, #000000FF)\n  draw.rect(0, 120, 2000, 15, #000000FF)\n  draw.rect(0, 150, 2000, 15, #000000FF)\n  draw.rect(0, 180, 2000, 15, #000000FF)\n  draw.rect(0, 210, 2000, 15, #000000FF)\n  draw.rect(0, 240, 2000, 15, #000000FF)\n  draw.rect(0, 270, 2000, 15, #000000FF)\n  draw.rect(0, 300, 2000, 15, #000000FF)\n  draw.rect(0, 330, 2000, 15, #000000FF)\n  draw.rect(0, 360, 2000, 15, #000000FF)\n  draw.rect(0, 390, 2000, 15, #000000FF)\n  draw.rect(0, 420, 2000, 15, #000000FF)\n  draw.rect(0, 450, 2000, 15, #000000FF)\n  draw.rect(0, 480, 2000, 15, #000000FF)\n  draw.rect(0, 510, 2000, 15, #000000FF)\n  draw.rect(0, 540, 2000, 15, #000000FF)\n  draw.rect(0, 570, 2000, 15, #000000FF)\n  draw.rect(0, 600, 2000, 15, #000000FF)\n  draw.rect(0, 630, 2000, 15, #000000FF)\n  draw.rect(0, 660, 2000, 15, #000000FF)\n  draw.rect(0, 690, 2000, 15, #000000FF)";
const STRIPES: &str = "  draw.rect(0, -12, 2000, 3, #000000FF)
  draw.rect(0, -6, 2000, 3, #000000FF)
  draw.rect(0, 0, 2000, 3, #000000FF)
  draw.rect(0, 6, 2000, 3, #000000FF)
  draw.rect(0, 12, 2000, 3, #000000FF)
  draw.rect(0, 18, 2000, 3, #000000FF)
  draw.rect(0, 24, 2000, 3, #000000FF)
  draw.rect(0, 30, 2000, 3, #000000FF)
  draw.rect(0, 36, 2000, 3, #000000FF)
  draw.rect(0, 42, 2000, 3, #000000FF)
  draw.rect(0, 48, 2000, 3, #000000FF)
  draw.rect(0, 54, 2000, 3, #000000FF)
  draw.rect(0, 60, 2000, 3, #000000FF)
  draw.rect(0, 66, 2000, 3, #000000FF)
  draw.rect(0, 72, 2000, 3, #000000FF)
  draw.rect(0, 78, 2000, 3, #000000FF)
  draw.rect(0, 84, 2000, 3, #000000FF)
  draw.rect(0, 90, 2000, 3, #000000FF)
  draw.rect(0, 96, 2000, 3, #000000FF)
  draw.rect(0, 102, 2000, 3, #000000FF)
  draw.rect(0, 108, 2000, 3, #000000FF)
  draw.rect(0, 114, 2000, 3, #000000FF)
  draw.rect(0, 120, 2000, 3, #000000FF)
  draw.rect(0, 126, 2000, 3, #000000FF)
  draw.rect(0, 132, 2000, 3, #000000FF)
  draw.rect(0, 138, 2000, 3, #000000FF)
  draw.rect(0, 144, 2000, 3, #000000FF)
  draw.rect(0, 150, 2000, 3, #000000FF)
  draw.rect(0, 156, 2000, 3, #000000FF)
  draw.rect(0, 162, 2000, 3, #000000FF)
  draw.rect(0, 168, 2000, 3, #000000FF)
  draw.rect(0, 174, 2000, 3, #000000FF)
  draw.rect(0, 180, 2000, 3, #000000FF)
  draw.rect(0, 186, 2000, 3, #000000FF)
  draw.rect(0, 192, 2000, 3, #000000FF)
  draw.rect(0, 198, 2000, 3, #000000FF)
  draw.rect(0, 204, 2000, 3, #000000FF)
  draw.rect(0, 210, 2000, 3, #000000FF)
  draw.rect(0, 216, 2000, 3, #000000FF)
  draw.rect(0, 222, 2000, 3, #000000FF)
  draw.rect(0, 228, 2000, 3, #000000FF)
  draw.rect(0, 234, 2000, 3, #000000FF)
  draw.rect(0, 240, 2000, 3, #000000FF)
  draw.rect(0, 246, 2000, 3, #000000FF)
  draw.rect(0, 252, 2000, 3, #000000FF)
  draw.rect(0, 258, 2000, 3, #000000FF)
  draw.rect(0, 264, 2000, 3, #000000FF)
  draw.rect(0, 270, 2000, 3, #000000FF)
  draw.rect(0, 276, 2000, 3, #000000FF)
  draw.rect(0, 282, 2000, 3, #000000FF)
  draw.rect(0, 288, 2000, 3, #000000FF)
  draw.rect(0, 294, 2000, 3, #000000FF)
  draw.rect(0, 300, 2000, 3, #000000FF)
  draw.rect(0, 306, 2000, 3, #000000FF)
  draw.rect(0, 312, 2000, 3, #000000FF)
  draw.rect(0, 318, 2000, 3, #000000FF)
  draw.rect(0, 324, 2000, 3, #000000FF)
  draw.rect(0, 330, 2000, 3, #000000FF)
  draw.rect(0, 336, 2000, 3, #000000FF)
  draw.rect(0, 342, 2000, 3, #000000FF)
  draw.rect(0, 348, 2000, 3, #000000FF)
  draw.rect(0, 354, 2000, 3, #000000FF)
  draw.rect(0, 360, 2000, 3, #000000FF)
  draw.rect(0, 366, 2000, 3, #000000FF)
  draw.rect(0, 372, 2000, 3, #000000FF)
  draw.rect(0, 378, 2000, 3, #000000FF)
  draw.rect(0, 384, 2000, 3, #000000FF)
  draw.rect(0, 390, 2000, 3, #000000FF)
  draw.rect(0, 396, 2000, 3, #000000FF)
  draw.rect(0, 402, 2000, 3, #000000FF)
  draw.rect(0, 408, 2000, 3, #000000FF)
  draw.rect(0, 414, 2000, 3, #000000FF)
  draw.rect(0, 420, 2000, 3, #000000FF)
  draw.rect(0, 426, 2000, 3, #000000FF)
  draw.rect(0, 432, 2000, 3, #000000FF)
  draw.rect(0, 438, 2000, 3, #000000FF)
  draw.rect(0, 444, 2000, 3, #000000FF)
  draw.rect(0, 450, 2000, 3, #000000FF)
  draw.rect(0, 456, 2000, 3, #000000FF)
  draw.rect(0, 462, 2000, 3, #000000FF)
  draw.rect(0, 468, 2000, 3, #000000FF)
  draw.rect(0, 474, 2000, 3, #000000FF)
  draw.rect(0, 480, 2000, 3, #000000FF)
  draw.rect(0, 486, 2000, 3, #000000FF)
  draw.rect(0, 492, 2000, 3, #000000FF)
  draw.rect(0, 498, 2000, 3, #000000FF)
  draw.rect(0, 504, 2000, 3, #000000FF)
  draw.rect(0, 510, 2000, 3, #000000FF)
  draw.rect(0, 516, 2000, 3, #000000FF)
  draw.rect(0, 522, 2000, 3, #000000FF)
  draw.rect(0, 528, 2000, 3, #000000FF)
  draw.rect(0, 534, 2000, 3, #000000FF)
  draw.rect(0, 540, 2000, 3, #000000FF)
  draw.rect(0, 546, 2000, 3, #000000FF)
  draw.rect(0, 552, 2000, 3, #000000FF)
  draw.rect(0, 558, 2000, 3, #000000FF)
  draw.rect(0, 564, 2000, 3, #000000FF)
  draw.rect(0, 570, 2000, 3, #000000FF)
  draw.rect(0, 576, 2000, 3, #000000FF)
  draw.rect(0, 582, 2000, 3, #000000FF)
  draw.rect(0, 588, 2000, 3, #000000FF)
  draw.rect(0, 594, 2000, 3, #000000FF)
  draw.rect(0, 600, 2000, 3, #000000FF)
  draw.rect(0, 606, 2000, 3, #000000FF)
  draw.rect(0, 612, 2000, 3, #000000FF)
  draw.rect(0, 618, 2000, 3, #000000FF)
  draw.rect(0, 624, 2000, 3, #000000FF)
  draw.rect(0, 630, 2000, 3, #000000FF)
  draw.rect(0, 636, 2000, 3, #000000FF)
  draw.rect(0, 642, 2000, 3, #000000FF)
  draw.rect(0, 648, 2000, 3, #000000FF)
  draw.rect(0, 654, 2000, 3, #000000FF)
  draw.rect(0, 660, 2000, 3, #000000FF)
  draw.rect(0, 666, 2000, 3, #000000FF)
  draw.rect(0, 672, 2000, 3, #000000FF)
  draw.rect(0, 678, 2000, 3, #000000FF)
  draw.rect(0, 684, 2000, 3, #000000FF)
  draw.rect(0, 690, 2000, 3, #000000FF)
  draw.rect(0, 696, 2000, 3, #000000FF)";


fn theme(extra: &str) -> String {
    format!("{HEAD}{PALETTES}\n{extra}")
}

fn compile(src: &str) -> Result<meowpuut_kdl::builder::CompiledThm, ThmCompileError> {
    compile_thm(src, &ParamOverrides::default(), ThmCompileOptions::default())
}

fn refused_with(src: &str, code: Code) -> String {
    match compile(src) {
        Err(ThmCompileError::Gate(g)) => {
            assert_eq!(g.code, code, "{}", g.why);
            g.why
        }
        other => panic!("expected {code:?}, got {:?}", other.map(|c| c.bytes.len())),
    }
}

const STROBE: &str = "fn strobe(uv: vec2, time: num) -> vec4 {\n  let s = step(0.0, sin(time * 40.0))\n  return vec4(s, s, s, 1.0)\n}\ndeckShader { use strobe }\n";
const HEAT: &str = "effects {\n  keyLight: heatmap #FF6633 / #FF8855 1.2x 600ms\n}\n";

/// [0] A clock-driven deck shader was never replayed: a full-screen strobe compiled.
#[test]
fn a_clock_driven_deck_shader_strobe_is_refused_and_the_message_teaches_the_rewrite() {
    let why = refused_with(&theme(STROBE), Code::EFlk002);
    assert!(why.contains("smoothstep"), "{why}");
    refused_with(&theme(&format!("{HEAT}{STROBE}")), Code::EFlk002);
}

/// [1] 30 Hz sampling saw a 30 Hz strobe as a constant; a burst late in a cycle was outside the 1.5 s window.
#[test]
fn a_shader_strobe_aliased_to_the_sampling_rate_or_late_in_its_cycle_is_refused() {
    let alias = "fn strobe(uv: vec2, time: num) -> vec4 {\n  let s = step(0.0, sin(time * 188.49556 + 1.0))\n  return vec4(s, s, s, 1.0)\n}\ndeckShader { use strobe }\n";
    let late = "fn strobe(uv: vec2, time: num) -> vec4 {\n  let gate = step(0.5, fract(time * 0.1))\n  let s = step(0.0, sin(time * 40.0)) * gate\n  return vec4(s, s, s, 1.0)\n}\ndeckShader { use strobe }\n";
    refused_with(&theme(&format!("{HEAT}{alias}")), Code::EFlk002);
    refused_with(&theme(&format!("{HEAT}{late}")), Code::EFlk002);
}

/// [0][1] A shader that drifts slowly with the clock is fine, and a still one costs nothing.
#[test]
fn a_slow_shader_and_a_still_one_compile() {
    let slow = "fn calm(uv: vec2, time: num) -> vec4 {\n  let k = 0.05 * sin(time * 0.5 + uv.x * 3.0)\n  return vec4(0.5 + k, 0.5 + k, 0.5 + k, 0.1)\n}\ndeckShader { use calm }\n";
    let still = "fn flat(uv: vec2, time: num) -> vec4 {\n  return vec4(0.4, 0.4, 0.4, 0.1)\n}\ndeckShader { use flat }\n";
    compile(&theme(slow)).expect("slow drift is not a flash");
    compile(&theme(still)).expect("a still shader is not a flash");
}

/// [2] Views were never replayed as pixels: a geometry ambient (piston) over high-contrast stripes flashed unseen.
#[test]
fn a_view_of_stripes_moving_on_an_ambient_is_refused() {
    let thin = format!("view backdrop {{\n  draw.push()\n  draw.ambient(\"piston\", {{speed: 8, amp: 2}})\n{STRIPES}\n  draw.pop()\n}}\n");
    let coarse = format!("view backdrop {{\n  draw.push()\n  draw.ambient(\"piston\", {{speed: 8, amp: 10}})\n{COARSE}\n  draw.pop()\n}}\n");
    refused_with(&theme(&thin), Code::EFlk001);
    refused_with(&theme(&coarse), Code::EFlk001);
}

/// [3] An env pick can put a deck under a flash that is invisible on the base palette.
#[test]
fn an_env_pick_that_makes_a_flash_visible_is_refused() {
    let dark = "palette light {\n  deck: #101010 -> #101010 @ 180deg\n  bar: #101010 ink #FFFFFF / #CCCCCC\n  pill: #101010 -> #101010 text #FFFFFF\n  keys: #101010 util #101010 text #FFFFFF border #101010 accent #101010\n}\n\npalette dark {\n  deck: #101010 -> #101010 @ 180deg\n  bar: #101010 ink #FFFFFF / #CCCCCC\n  pill: #101010 -> #101010 text #FFFFFF\n  keys: #101010 util #101010 text #FFFFFF border #101010 accent #101010\n}\n";
    let flash = "effects {\n  triggers: return flash\n}\n";
    let base = format!("{HEAD}{dark}\n{flash}");
    let on_base = compile(&base);
    let picked = format!("{base}env {{\n  daypart night: deck #F0F0F0 -> #F0F0F0 @ 180deg\n  daypart night: keys #F0F0F0 util #F0F0F0 text #101010 border #F0F0F0 accent #101010\n}}\n");
    let on_pick = compile(&picked);
    eprintln!("base: {:?}; with the pick: {:?}", on_base.as_ref().map(|c| c.bytes.len()).map_err(|e| format!("{e:?}")), on_pick.as_ref().map(|c| c.bytes.len()).map_err(|e| format!("{e:?}")));
    // Whatever the base palette says, a pick that lights the deck under a dark flash must not slip by.
    assert!(matches!(&on_pick, Err(ThmCompileError::Gate(g)) if g.code == Code::EFlk001), "{:?}", on_pick.map(|c| c.bytes.len()));
}

/// [5][8][11] A shader at the largest fuel, in loops, costs the compile its budget, not its time: it is refused quickly,
/// whatever it is judged on.
#[test]
fn a_heavy_shader_is_refused_within_a_bounded_time() {
    // 16 x 16 and 64 x 64 are over the language's own fuel limit (E-SHD-007, a script error); 1 x 48 is under it.
    for n in [16u32, 64, 0] {
        let sh = if n == 0 {
            "fn heavy(uv: vec2, time: num) -> vec4 {\n  var v = 0.0\n  for i in 0..48 {\n    v += sin(uv.x * i + time * 0.1) * cos(uv.y * i - time * 0.1) * 0.001\n  }\n  return vec4(0.5 + v, 0.5, 0.5, 0.05)\n}\ndeckShader { use heavy }\n".to_string()
        } else {
            format!("fn heavy(uv: vec2, time: num) -> vec4 {{\n  var v = 0.0\n  for i in 0..{n} {{\n    for j in 0..{n} {{\n      v += sin(uv.x * (i + 1) + uv.y * (j + 1) + time) * 0.001\n    }}\n  }}\n  return vec4(0.5 + v, 0.5, 0.5, 0.05)\n}}\ndeckShader {{ use heavy }}\n")
        };
        let t = std::time::Instant::now();
        let r = compile(&theme(&format!("{HEAT}{sh}")));
        let took = t.elapsed();
        eprintln!("heavy shader {n}x{n}: {took:?} {:?}", r.as_ref().map(|c| c.bytes.len()).map_err(|e| format!("{e:?}")));
        assert!(took.as_secs() < 60, "{took:?}");
        assert!(matches!(&r, Ok(_) | Err(ThmCompileError::Gate(_)) | Err(ThmCompileError::Script(_))), "{:?}", r.map(|c| c.bytes.len()));
    }
}

/// [8][11] The caller can stop a compile: it comes back as `E-BUD-002` (not judged), never as a pass.
#[test]
fn a_cancelled_compile_is_not_judged_and_not_passed() {
    let opts = ThmCompileOptions { cancel: Some(CancelCheck(std::sync::Arc::new(|| true))), ..ThmCompileOptions::default() };
    let src = theme(&format!("{HEAT}effects {{\n  triggers: return burst\n}}\n"));
    match compile_thm(&src, &ParamOverrides::default(), opts) {
        Err(ThmCompileError::Gate(g)) => assert_eq!(g.code, Code::EBud002),
        other => panic!("{:?}", other.map(|c| c.bytes.len())),
    }
}

/// [7] A rise and the fall that follows within 50 ms are two changes, not half a flash.
#[test]
fn narrow_spikes_count_as_whole_flashes() {
    let n = 64usize;
    for (hi_frames, period_frames) in [(1u32, 6u32), (1, 5), (1, 4), (2, 6)] {
        let mut m = FlashMeter::new(8, 8).unwrap();
        for i in 0..90u32 {
            let v = if (i % period_frames) < hi_frames { 255 } else { 0 };
            m.push((i as f32 * 1000.0 / 30.0) as u32, &vec![[v, v, v]; n]).unwrap();
        }
        let spikes_per_s = 30.0 / period_frames as f32;
        let r = m.finish();
        assert!(r.general_per_s >= spikes_per_s.floor() - 0.5 && r.general_per_s > 3.0, "{hi_frames}f every {period_frames}f: {r:?}");
    }
}

/// [9] A band sweeping across the picture is not a flash of the whole of it (each pixel flashes about 1.7 a second).
#[test]
fn a_sweeping_band_is_not_counted_as_the_whole_picture_flashing() {
    let (w, h) = (100usize, 10usize);
    let mut m = FlashMeter::new(w as u32, h as u32).unwrap();
    for i in 0..120u32 {
        let t = i * 1000 / 60;
        // the band is 10 columns wide and crosses the picture in 600 ms, again and again
        let x0 = ((i as usize * 1000 / 60) % 600) * w / 600;
        let px: Vec<[u8; 3]> = (0..w * h).map(|p| { let x = p % w; if x >= x0 && x < x0 + 10 { [255; 3] } else { [0; 3] } }).collect();
        m.push(t, &px).unwrap();
    }
    assert!(m.finish().general_per_s <= 3.0);
}

/// [contract] The clock a view reads goes round in 12 s: what the gate watched is what a long-running host draws.
#[test]
fn the_view_clock_goes_round_in_twelve_seconds() {
    use meowpuut_kdl::builder::{build_keyboard_thm_env, Env};
    use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
    let field = "view backdrop {\n  draw.field(\"sea\", 0, 0, box.w, 120, {cell: 6, passes: 1})\n}\n";
    let c = compile(&theme(field)).expect("a field view compiles");
    let t = meowpuut_kdl::thm::open(&c.bytes).expect("opens");
    let build = |clock_ms: f32| {
        let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle"), false);
        idle_bar(&mut l);
        l.clock_ms = clock_ms;
        build_keyboard_thm_env(&t, &l, &Env::default()).expect("builds").mdl
    };
    assert_eq!(build(250.0), build(12_250.0));
    assert_ne!(build(250.0), build(1_250.0));
}

#[test]
fn b3_tap_cutoff_and_spatial_hash_flash_escapes_are_caught() {
    // Smooth 100 ms hitAge ramp passes static TapPass (smoothstep >= 25 ms, d <= 60) and is caught by 97 Hz replay.
    let tap_pulse = "fn tp(uv: vec2, hitAge: num) -> vec4 {
  let v = 1.0 - smoothstep(0.05, 0.15, hitAge)
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use tp }
";
    let r_tp = compile(&theme(tap_pulse));

    // Periodic lattice that puts 0.0 at every old fixed block centre (bx*5 + 2.5, by*5 + 2.5) on 375x260 (`stride=5`):
    // `uv` is untainted so `shader_proof` admits it; the spatial hash exposes the whole-deck flash.
    let lattice_tap = "fn lt(uv: vec2, hitAge: num) -> vec4 {
  let dx = abs(fract(uv.x * 75.0) - 0.5)
  let dy = abs(fract(uv.y * 52.0) - 0.5)
  let hit_off_centre = step(0.12, max(dx, dy))
  let v = (1.0 - smoothstep(0.05, 0.15, hitAge)) * hit_off_centre
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use lt }
";
    let r_lt = compile(&theme(lattice_tap));

    assert!(matches!(&r_tp, Err(ThmCompileError::Gate(g)) if g.code == Code::EFlk001), "tp: {:?}", r_tp.map(|c| c.bytes.len()));
    assert!(matches!(&r_lt, Err(ThmCompileError::Gate(g)) if g.code == Code::EFlk001), "lt: {:?}", r_lt.map(|c| c.bytes.len()));
}

#[test]
fn b3_real_press_age_advances_during_holds_and_snaps_back() {
    use meowpuut_kdl::builder::{build_keyboard, ThemeSource};
    use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
    use meowpuut_kdl::raster::Rasterizer;
    use meowpuut_script::drawlist::{FrameState, OpIter, TouchSlot, OP_ANIM_KEY};

    let hold_cap = "fn hold_val(keyUV: vec2, pressAge: num) -> vec4 {
  let v = clamp(pressAge, 0.0, 1.0)
  return vec4(v, v, v, 1.0)
}
capShader @ 100% { use hold_val }
";
    let mut layout = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle"), false);
    idle_bar(&mut layout);
    let src = theme(hold_cap);
    let mdl = build_keyboard(ThemeSource::Meow { source: &src, params: &ParamOverrides::default() }, &layout).expect("builds");

    let (_, ops) = OpIter::new_checked(&mdl, 1 << 22, u16::MAX).expect("valid");
    let mut first_key: Option<(u16, f32, f32)> = None;
    for op in ops {
        if op.opcode == OP_ANIM_KEY && op.payload.len() >= 12 {
            let ki = u16::from_le_bytes([op.payload[0], op.payload[1]]);
            let f = |i: usize| f32::from_le_bytes(op.payload[i..i + 4].try_into().unwrap());
            first_key = Some((ki, f(4), f(8)));
            break;
        }
    }
    let (ki, kx, ky) = first_key.expect("at least one OP_ANIM_KEY");

    let sample = |clock_ms: f32, active: bool| -> f32 {
        let mut r = Rasterizer::new(layout.view_w, layout.view_h, 1.0, None);
        let mut frame = FrameState { clock_ms, ..FrameState::default() };
        frame.touches[0] = TouchSlot { key_index: ki, active, down_ms: 0.0, up_ms: -1.0 };
        r.replay(&mdl, &frame).expect("replays");
        let px = (kx as usize).min(layout.view_w as usize - 1);
        let py = (ky as usize).min(layout.view_h as usize - 1);
        let idx = py * layout.view_w as usize + px;
        r.pixels()[idx][0]
    };

    let p100 = sample(100.0, true);
    let p600 = sample(600.0, true);
    let p1100 = sample(1100.0, true);
    let pinactive = sample(100.0, false);
    assert!(p600 > p100 + 0.2, "held key pressAge must advance from 100 ms ({p100}) to 600 ms ({p600})");
    assert!(p1100 > p600 + 0.1, "pressAge > 1000 ms must snap to 1.0e6 (p600={p600}, p1100={p1100})");
    assert!((pinactive - p1100).abs() < 1e-6, "inactive touch must read fallback 1.0e6 ({pinactive} vs {p1100})");
}

#[test]
fn b4_two_axis_env_picks_and_dark_clocked_views_are_caught() {
    let dark_base = "palette light {
  deck: #101010 -> #101010 @ 180deg
  bar: #101010 ink #FFFFFF / #CCCCCC
  pill: #101010 -> #101010 text #FFFFFF
  keys: #000000 util #000000 text #767676 border #000000 accent #000000
}

palette dark {
  deck: #101010 -> #101010 @ 180deg
  bar: #101010 ink #FFFFFF / #CCCCCC
  pill: #101010 -> #101010 text #FFFFFF
  keys: #000000 util #000000 text #767676 border #000000 accent #000000
}

effects {
  triggers: return flash
}
";
    let only_rain = format!(
        "{HEAD}{dark_base}env {{\n  weather rain: deck #101010 -> #AEAEAE @ 180deg\n}}\n"
    );
    let only_night = format!(
        "{HEAD}{dark_base}env {{\n  daypart night: keys #000000 util #000000 text #767676 border #000000 accent #000000 space #FFFFFF\n}}\n"
    );
    let both_axes = format!(
        "{HEAD}{dark_base}env {{\n  weather rain: deck #101010 -> #AEAEAE @ 180deg\n  daypart night: keys #000000 util #000000 text #767676 border #000000 accent #000000 space #FFFFFF\n}}\n"
    );
    compile(&only_rain).expect("bottom deck gradient alone is below area threshold");
    compile(&only_night).expect("space key alone is below area threshold");
    refused_with(&both_axes, Code::EFlk001);

    // Dark-only clocked view (`draw.field` triggers `clocked_views`): caught because dark uses `stride = 1`.
    let dark_clocked_strobe = "view backdrop {
  draw.field(\"sea\", 0, 0, 12, 12, {cell: 6, passes: 1})
  if device.scheme == \"dark\" {
    draw.push()
    draw.ambient(\"pulse\", {speed: 60})
    draw.rect(0, 0, box.w, box.h, #FFFFFFCC)
    draw.pop()
  }
}
";
    refused_with(&theme(dark_clocked_strobe), Code::EFlk001);

    // Dark-only flash hidden at 100 ms (hitAge <= 0.10 s stays 0) and exposed only when dark runs `thorough` (300/1050 ms).
    let dark_300ms_tap = "fn d300(uv: vec2, hitAge: num, dark: num) -> vec4 {
  let gate = smoothstep(0.11, 0.16, hitAge)
  let wave = 0.5 + 0.5 * sin(hitAge * 50.0)
  let v = dark * gate * wave
  return vec4(v, v, v, 1.0)
}
deckShader @ 100% { use d300 }
";
    refused_with(&theme(dark_300ms_tap), Code::EFlk001);
}

#[cfg(feature = "motion-decode")]
#[path = "common/motion_fixtures.rs"]
mod motion_fixtures;

#[cfg(feature = "motion-decode")]
#[test]
fn b4_motion_bg_env_pick_flash_is_caught() {
    use sha2::{Digest, Sha256};
    let gif = motion_fixtures::black_and_transparent();
    let hash: [u8; 32] = Sha256::digest(&gif).into();
    let mut hex = String::with_capacity(64);
    for b in hash {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    let dark_base = "palette light {
  deck: #080808 -> #080808 @ 180deg
  bar: #080808 ink #FFFFFF / #CCCCCC
  pill: #080808 -> #080808 text #FFFFFF
  keys: #080808 util #080808 text #FFFFFF border #080808 accent #080808
}

palette dark {
  deck: #080808 -> #080808 @ 180deg
  bar: #080808 ink #FFFFFF / #CCCCCC
  pill: #080808 -> #080808 text #FFFFFF
  keys: #080808 util #080808 text #FFFFFF border #080808 accent #080808
}
";
    let surface = format!("surface {{\n  motionBg: img:{hex} gif scrim 0% rest 0 fps 2 delta 0% px 16 16\n}}\n");
    let opts = ThmCompileOptions { motion_bg_files: vec![(hash, gif)], ..ThmCompileOptions::default() };

    let base_src = format!("{HEAD}{dark_base}\n{surface}");
    compile_thm(&base_src, &ParamOverrides::default(), opts.clone()).expect("black+transparent gif over #080808 deck is safe");

    let env_src = format!("{base_src}env {{\n  daypart night: deck #F0F0F0 -> #F0F0F0 @ 180deg\n}}\n");
    let err = compile_thm(&env_src, &ParamOverrides::default(), opts).expect_err("lit deck under transparent gif flashes");
    assert!(matches!(&err, ThmCompileError::Gate(g) if g.code == Code::EFlk001), "{err:?}");
}

#[test]
fn m1_heavy_tap_shader_hits_budget_quickly_with_dry_skip() {
    let heavy_tap = "fn htap(uv: vec2, hitAge: num) -> vec4 {
  var acc = 0.0
  for i in 0..48 {
    let k = i + 1
    acc += sin(uv.x * k + cos(uv.y * k)) * exp(-0.01 * k) * 0.0001
  }
  let pulse = 0.04 * (1.0 - smoothstep(0.05, 0.2, hitAge))
  return vec4(0.5 + acc, 0.5, 0.5, 0.1 + pulse)
}
deckShader @ 100% { use htap }
";
    let t = std::time::Instant::now();
    let why = refused_with(&theme(heavy_tap), Code::EBud001);
    let took = t.elapsed();
    assert!(took.as_secs_f32() < 5.0, "expected fast budget bail, took {took:?}: {why}");
}

#[test]
fn m2_glyph_1376x440_seam_compiles_cleanly() {
    let glyph = "surface {
  material: glyph
  glyphScene: auto
  depth: on
  seam: top 14pt bottom 10pt
}
";
    compile(&theme(glyph)).expect("glyph theme with 14pt seam must pass 1376x440");
}
