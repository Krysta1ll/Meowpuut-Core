//! Mew plan v2.1, C8: `feel`, `hint` and `env` (docs/mew/FEEL-ENV.md), the motion a theme derives, and the gates the
//! main app's compile runs.

use meowpuut_kdl::builder::{
    build_keyboard, build_keyboard_thm, build_keyboard_thm_env, compile_builtin_thm, compile_thm, BuildError, Env, LayoutState, ThemeSource,
    ThmCompileError, ThmCompileOptions,
};
use meowpuut_kdl::builtins::BUILTINS;
use meowpuut_kdl::profile::{capture, idle_bar, layout_from_capture};
use meowpuut_kdl::thm::{self, Tag};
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

fn theme(extra: &str) -> String {
    format!("{HEAD}{PALETTES}\n{extra}")
}

fn phone(dark: bool) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("capture"), dark);
    idle_bar(&mut l);
    l
}

fn compile(src: &str) -> Result<Vec<u8>, ThmCompileError> {
    compile_thm(src, &ParamOverrides::default(), ThmCompileOptions::default()).map(|c| c.bytes)
}

/// `(motion, rate_hz, field_clock_hz, env_axes)` of a THM's HINT.
fn hint(bytes: &[u8]) -> (u8, u8, u16, u32) {
    let t = thm::open(bytes).expect("opens");
    let (h, _) = t.section(Tag::HINT).expect("HINT");
    (h[4], h[5], u16::from_le_bytes([h[6], h[7]]), u32::from_le_bytes([h[24], h[25], h[26], h[27]]))
}

const SWIRL: &str = "fn swirl(uv: vec2, time: num, accent: vec3) -> vec4 {
  return vec4(accent * uv.x, 0.5)
}

deckShader @ 40% { use swirl }
";

/// Hand-labelled: does this theme move on its own (`live`) or only in answer to the user (`event`)?
#[test]
fn live_and_event_match_the_hand_labels() {
    // (label, source, live, field clock)
    let labelled: Vec<(&str, String, bool, u16)> = vec![
        ("plain colours", theme(""), false, 0),
        ("glass and a cloud bar", theme("surface {\n  material: enamel 72%\n  glass: cloud soft\n}\n"), false, 0),
        ("a still view", theme("view backdrop {\n  draw.rect(0, 0, box.w, 40, #3E6B6833)\n}\n"), false, 0),
        ("a built-in deck shader", theme("surface {\n  shader: liquidGlass speed 0.2x\n}\n"), true, 0),
        ("an author's deck shader", theme(SWIRL), true, 0),
        ("a field view", theme("view backdrop {\n  draw.field(\"sea\", 0, 0, box.w, 120, {cell: 6, passes: 1})\n}\n"), true, 30),
        ("an author asks for live", theme("hint {\n  motion: live\n}\n"), true, 0),
        ("press effects only", theme("effects {\n  kinematics: sink 1pt stiffness 240 damping 0.75 ripple 40% tilt 0deg\n}\n"), false, 0),
    ];
    for (label, src, live, clock) in labelled {
        let (motion, rate, field_clock, _) = hint(&compile(&src).unwrap_or_else(|e| panic!("{label}: {e}")));
        assert_eq!((motion == 1, field_clock), (live, clock), "{label}");
        assert_eq!(rate, 0, "{label}: no rate declared");
    }
    // The built-ins: 字景 is the one that moves.
    for skin in BUILTINS {
        let (motion, _, field_clock, _) = hint(&compile_builtin_thm(skin.id, 0).expect("built-in").bytes);
        let (live, clock) = if skin.id == "glyph" { (true, 12) } else { (false, 0) };
        assert_eq!((motion == 1, field_clock), (live, clock), "{}", skin.id);
    }
    // `rate` only means something for a live theme.
    let rated = compile(&theme("surface {\n  shader: liquidGlass speed 0.2x\n}\nhint {\n  rate: 60\n}\n")).expect("compiles");
    assert_eq!(hint(&rated).1, 60);
    let still_rated = compile(&theme("hint {\n  rate: 60\n}\n")).expect("compiles");
    assert_eq!(hint(&still_rated).1, 0);
}

fn sha(n: u8) -> [u8; 32] {
    [n; 32]
}

fn snd(n: u8) -> String {
    format!("snd:{}", format!("{n:02x}").repeat(32))
}

#[test]
fn feel_lines_become_the_feel_and_asst_sections() {
    let src = theme(&format!(
        "feel {{\n  sound: {} gain 80%\n  sound: {}\n  haptic: tap 0 0.6 0.4 0.03\n  haptic: tap 0 0.5 0.5 0.02 buzz 0.04 0.3 0.6 0.05\n  cue: letter role character sound 0 haptic 0 volume 70% pitch penta\n  cue: return sound 1 haptic 1\n  cue: anyKey\n}}\n",
        snd(1),
        snd(2)
    ));
    let opts = ThmCompileOptions { sounds: vec![(sha(1), 4096), (sha(2), 2048)], ..ThmCompileOptions::default() };
    let bytes = compile_thm(&src, &ParamOverrides::default(), opts).expect("compiles").bytes;
    let t = thm::open(&bytes).expect("FEEL and ASST pass the container checks");
    let (feel, _) = t.section(Tag::FEEL).expect("FEEL");
    assert_eq!((feel[4], feel[5], feel[6]), (2, 2, 3), "two sounds, two haptics, three cues");
    // First cue: event letter (3), role character (0), sound 0, haptic 0, volume 70% of 255, pitch penta.
    assert_eq!(&feel[16..22], &[3, 0, 0, 0, 179, 1]);
    // Second cue: return (5), any role, sounds 1 and haptic 1; the third has neither.
    assert_eq!(&feel[24..28], &[5, 0xFF, 1, 1]);
    assert_eq!(&feel[32..36], &[2, 0xFF, 0xFF, 0xFF]);
    let (asst, _) = t.section(Tag::ASST).expect("ASST");
    assert_eq!(u16::from_le_bytes([asst[4], asst[5]]), 2);
    assert_eq!((asst[8], u32::from_le_bytes([asst[12], asst[13], asst[14], asst[15]])), (1, 4096), "a sound, its size");
    assert_eq!(&asst[8 + 12..8 + 44], &sha(1));
    // The same file is one entry however often a sound is named.
    let twice = compile_thm(
        &theme(&format!("feel {{\n  sound: {}\n  sound: {} gain 50%\n}}\n", snd(1), snd(1))),
        &ParamOverrides::default(),
        ThmCompileOptions { sounds: vec![(sha(1), 10)], ..ThmCompileOptions::default() },
    )
    .expect("compiles")
    .bytes;
    let t2 = thm::open(&twice).expect("opens");
    assert_eq!(u16::from_le_bytes([t2.section(Tag::ASST).expect("ASST").0[4], 0]), 1);
}

fn problem(src: &str, opts: ThmCompileOptions) -> ThmCompileError {
    compile_thm(src, &ParamOverrides::default(), opts).expect_err("rejected")
}

#[test]
fn feel_lines_the_language_refuses() {
    let known = ThmCompileOptions { sounds: vec![(sha(1), 100)], ..ThmCompileOptions::default() };
    // A cue is chosen by event and key role only (E-TNT-002).
    for word in ["energy", "wpm", "combo", "hit", "rand"] {
        let src = theme(&format!("feel {{\n  sound: {}\n  cue: letter sound 0 {word} 3\n}}\n", snd(1)));
        match problem(&src, known.clone()) {
            ThmCompileError::Build(e) => assert_eq!(e.code(), Some(Code::ETnt002), "{word}"),
            other => panic!("{word}: {other}"),
        }
    }
    // A sound whose size the host did not give.
    let src = theme(&format!("feel {{\n  sound: {}\n}}\n", snd(9)));
    assert!(matches!(problem(&src, known.clone()), ThmCompileError::UnknownSound(s) if s == sha(9)));
    // A cue names sounds and haptics the block has; a key's haptic is at most 100 ms.
    let missing = theme(&format!("feel {{\n  sound: {}\n  cue: letter sound 3\n}}\n", snd(1)));
    assert!(matches!(problem(&missing, known.clone()), ThmCompileError::Build(BuildError::ThemeLine { .. })));
    let long = theme("feel {\n  haptic: buzz 0 0.5 0.5 0.4\n  cue: letter haptic 0\n}\n");
    assert!(matches!(problem(&long, known.clone()), ThmCompileError::Build(BuildError::ThemeLine { .. })));
    // Over a pattern's 2 s, 16 segments, or 20 sounds.
    let slow = theme("feel {\n  haptic: buzz 1.5 0.5 0.5 0.6\n}\n");
    assert!(matches!(problem(&slow, known.clone()), ThmCompileError::Build(_)));
    let many = format!("feel {{\n{}}}\n", (0..21).map(|_| format!("  sound: {}\n", snd(1))).collect::<String>());
    assert!(matches!(problem(&theme(&many), known), ThmCompileError::Build(_)));
}

const NIGHT_BAR: &str = "bar #2F2A26 ink #F4EEE8 / #A89E95";

fn with_night_bar() -> String {
    // The same theme as `theme("")` with the bar of the night written into both tones.
    let patched = PALETTES.replace("bar: #F4EEE8 ink #2B2520 / #7A7068", &format!("bar: {}", &NIGHT_BAR[4..]));
    format!("{HEAD}{patched}")
}

#[test]
fn an_env_pick_wears_its_tones_where_the_environment_matches() {
    let src = theme(&format!("env {{\n  daypart night: {NIGHT_BAR}\n}}\n"));
    let bytes = compile(&src).expect("compiles");
    let t = thm::open(&bytes).expect("opens");
    assert_eq!(hint(&bytes).3, 1, "the theme reads the daypart axis");
    let plain = ParamOverrides::default();
    for dark in [false, true] {
        let l = phone(dark);
        let night = Env { daypart: 4, ..Env::default() };
        let patched = build_keyboard(ThemeSource::Meow { source: &with_night_bar(), params: &plain }, &l).expect("source");
        assert!(build_keyboard_thm_env(&t, &l, &night).expect("THM").mdl == patched, "night draws the patched theme (dark {dark})");
        let base = build_keyboard(ThemeSource::Meow { source: &theme(""), params: &plain }, &l).expect("source");
        for env in [Env::default(), Env { daypart: 2, ..Env::default() }, Env { season: 4, ..Env::default() }] {
            assert!(build_keyboard_thm_env(&t, &l, &env).expect("THM").mdl == base, "{env:?} draws the theme as written");
        }
        assert!(build_keyboard_thm(&t, &l).expect("THM").mdl == base);
    }
}

#[test]
fn env_picks_of_different_axes_combine_on_different_groups() {
    let src = theme(&format!("env {{\n  daypart night: {NIGHT_BAR}\n  weather rain: accent #4A6FA5\n  battery low: pill #7A7068 -> #5A5048 text #FFFFFF\n}}\n"));
    let bytes = compile(&src).expect("compiles");
    assert_eq!(hint(&bytes).3, 0b10101, "daypart, weather and battery");
    let t = thm::open(&bytes).expect("opens");
    // The pill is the selected candidate's: it shows on a composing bar.
    let mut l = phone(false);
    l.candidates.clear();
    meowpuut_kdl::profile::composing_bar(&mut l, &["喵", "撲"]);
    let at = |env: Env| build_keyboard_thm_env(&t, &l, &env).expect("THM").mdl;
    let (night, rain, both) = (at(Env { daypart: 4, ..Env::default() }), at(Env { weather: 3, ..Env::default() }), at(Env { daypart: 4, weather: 3, ..Env::default() }));
    assert!(night != rain && both != night && both != rain, "each pick shows, and two together are both on");
    assert!(at(Env { daypart: 4, weather: 3, battery: 1, ..Env::default() }) != both, "a third axis changes the pill");
}

#[test]
fn an_env_that_never_said_power_mode_or_field_matches_none_of_their_picks() {
    use meowpuut_kdl::builder::{ENV_KNOWN_FIELD, ENV_KNOWN_MODE, ENV_KNOWN_POWER};
    // Value 1 of each axis is its zero-coded word: charging off, mode letters, field default.
    let src = theme(&format!("env {{\n  charging off: {NIGHT_BAR}\n}}\n"));
    let bytes = compile(&src).expect("compiles");
    let t = thm::open(&bytes).expect("opens");
    let l = phone(false);
    let at = |env: Env| build_keyboard_thm_env(&t, &l, &env).expect("THM").mdl;
    assert!(at(Env::default()) == at(Env { daypart: 2, ..Env::default() }), "all-zero env wears no charging pick");
    assert!(at(Env { known: ENV_KNOWN_POWER, ..Env::default() }) != at(Env::default()), "charging off, once known, is picked");
    assert!(at(Env { known: ENV_KNOWN_MODE | ENV_KNOWN_FIELD | 0xF8, ..Env::default() }) == at(Env::default()), "other axes' bits and bits 3-7 do not matter");
    for (line, known) in [("mode letters", ENV_KNOWN_MODE), ("field default", ENV_KNOWN_FIELD)] {
        let bytes = compile(&theme(&format!("env {{\n  {line}: {NIGHT_BAR}\n}}\n"))).expect("compiles");
        let t = thm::open(&bytes).expect("opens");
        let at = |env: Env| build_keyboard_thm_env(&t, &l, &env).expect("THM").mdl;
        assert!(at(Env::default()) == at(Env { known: !known & 7, ..Env::default() }), "{line}: unknown matches nothing");
        assert!(at(Env { known, ..Env::default() }) != at(Env::default()), "{line}: known matches");
    }
}

fn env_problem(extra: &str) -> Option<Code> {
    match compile(&theme(extra)) {
        Err(ThmCompileError::Build(e)) => e.code(),
        Err(ThmCompileError::Gate(g)) => Some(g.code),
        Err(other) => panic!("{other}"),
        Ok(_) => None,
    }
}

#[test]
fn env_rules_and_the_corner_contrast_gate() {
    // One field depends on one axis: `bar` picked by two axes is E-ENV-001; one axis, many values, is fine.
    assert_eq!(env_problem(&format!("env {{\n  daypart night: {NIGHT_BAR}\n  weather rain: bar #3A3F4A ink #FFFFFF / #CCCCCC\n}}\n")), Some(Code::EEnv001));
    assert_eq!(env_problem(&format!("env {{\n  daypart night: {NIGHT_BAR}\n  daypart dawn: bar #F0E0D0 ink #2B2520 / #7A7068\n}}\n")), None);
    // Words that name typing are refused in an env line too.
    assert_eq!(env_problem("env {\n  daypart night: bar #2F2A26 ink #F4EEE8 / #A89E95 wpm\n}\n"), Some(Code::ETnt002));
    // Unknown axes and values are not drawn.
    assert!(matches!(compile(&theme("env {\n  moonphase full: bar #000000\n}\n")), Err(ThmCompileError::Build(_))));
    assert!(matches!(compile(&theme("env {\n  daypart noon: bar #000000\n}\n")), Err(ThmCompileError::Build(_))));
    // Legibility at every corner: the bar's ink and the keys' text must hold 4.5:1 on their fill under each pick.
    assert_eq!(env_problem("env {\n  weather fog: bar #B0B0B0 ink #C0C0C0 / #C0C0C0\n}\n"), Some(Code::EEnv002));
    assert_eq!(env_problem("env {\n  daypart dusk: keys #6E4F3A util #5E4030 text #7A5A44 border #CFC5BB\n}\n"), Some(Code::EEnv002));
    assert_eq!(env_problem("env {\n  weather snow: bar #FFFFFF ink #222222 / #444444\n}\n"), None);
    // The pick that fails is the one named, not the theme's own palette.
    assert!(compile(&theme("")).is_ok());
}

fn prms_count(bytes: &[u8]) -> Option<u16> {
    let t = thm::open(bytes).expect("opens");
    // PRMS is Core's own: read through the container, not `mkd_thm_section`.
    let idx = t.index().find(Tag::PRMS)?;
    let b = &bytes[idx.offset as usize..(idx.offset + idx.len) as usize];
    Some(u16::from_le_bytes([b[8], b[9]]))
}

#[test]
fn a_keyboard_theme_declares_up_to_32_params_of_every_type() {
    let decls = |n: usize| -> String {
        let mut s = String::from("params {\n  tone: \"sea\" | \"dusk\" | \"ink\" = \"sea\"\n  bold: bool = false\n  glow: color = #4080C0\n");
        for i in 0..n.saturating_sub(3) {
            s.push_str(&format!("  n{i}: num = 1 in 0..4 step 1\n"));
        }
        s.push_str("}\n");
        s
    };
    let src = |n| format!("{HEAD}{}\n{PALETTES}", decls(n));
    let at_cap = compile(&src(32)).expect("32 params compile");
    assert_eq!(prms_count(&at_cap), Some(32));
    match compile(&src(33)) {
        Err(ThmCompileError::Script(r)) => assert!(r.diagnostics.iter().any(|d| d.code == Code::ELim004), "{:?}", r.diagnostics),
        other => panic!("33 params: {:?}", other.map(|b| b.len())),
    }
    // Every type reaches PRMS, and a theme without params has none.
    assert_eq!(prms_count(&compile(&src(3)).expect("compiles")), Some(3));
    assert_eq!(prms_count(&compile(&theme("")).expect("compiles")), None);
}
