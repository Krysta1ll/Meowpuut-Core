//! The Pinyin reading under a Zhuyin letter on a keyboard Core draws (`KeyMetric::pinyin_hint`): at the cap's foot with
//! the letter raised above it, as iOS `KeyCapView` lays it out, breathing on the list's own clock where the host's own
//! keys breathe it (iOS) and still where they do not (Android). Until 1.6.2 the hosts sent it in `hint`, and Core drew
//! it as a swipe-tone mark in the top-right corner, over the letter, never breathing.

use meowpuut_kdl::builder::{build_keyboard, KeyMetric, KeyRole, LayoutState, ThemeSource};
use meowpuut_script::drawlist::{eval_anim_ambient, FrameState, OpIter, OP_ANIM_AMBIENT, OP_TEXT};
use meowpuut_script::ParamOverrides;

const RAIN_POND: &str = include_str!("../../../skins/showcase/rain_pond.meow");

fn key(col: u16, label: &str, hint: &str, pinyin: &str, dimmed: bool) -> KeyMetric {
    KeyMetric {
        id: format!("r0c{col}"),
        label: label.into(),
        hint: hint.into(),
        pinyin_hint: pinyin.into(),
        x: 4.0 + 40.0 * f32::from(col),
        y: 88.0,
        w: 36.0,
        h: 46.0,
        corner_radius: 8.5,
        row: 0,
        col,
        role: KeyRole::Character,
        icon_id: 0,
        has_menu_dot: false,
        dimmed,
        label_pt: 0.0,
    }
}

/// Three readings (one on a dimmed cap) and a swipe-tone mark.
fn layout() -> LayoutState {
    LayoutState {
        keys: vec![key(0, "ㄅ", "", "b", false), key(1, "ㄆ", "", "p", false), key(2, "ㄇ", "", "m", true), key(3, "e", "ˊ", "", false)],
        ..LayoutState::default()
    }
}

struct Text {
    text: String,
    x: f32,
    baseline: f32,
    size: f32,
    rgba: u32,
}

struct Drawn {
    texts: Vec<Text>,
    /// The breaths: `ANIM_AMBIENT` kind 3 payloads at the readings' speed.
    breaths: Vec<Vec<u8>>,
    /// Every `ANIM_AMBIENT` of the list, of any kind.
    ambients: usize,
}

fn draw(src: ThemeSource<'_>, l: &LayoutState) -> Drawn {
    let mdl = build_keyboard(src, l).expect("builds");
    let (_, ops) = OpIter::new_checked(&mdl, 1 << 22, u16::MAX).expect("valid");
    let f = |p: &[u8], at: usize| f32::from_le_bytes(p[at..at + 4].try_into().unwrap());
    let mut d = Drawn { texts: Vec::new(), breaths: Vec::new(), ambients: 0 };
    for op in ops {
        match op.opcode {
            OP_TEXT => {
                let len = usize::from(u16::from_le_bytes([op.payload[18], op.payload[19]]));
                let text = String::from_utf8(op.payload[20..20 + len].to_vec()).unwrap();
                let rgba = u32::from_le_bytes(op.payload[12..16].try_into().unwrap());
                d.texts.push(Text { text, x: f(op.payload, 0), baseline: f(op.payload, 4), size: f(op.payload, 8), rgba });
            }
            OP_ANIM_AMBIENT => {
                d.ambients += 1;
                if op.payload[0] == 3 && (f(op.payload, 12) - std::f32::consts::PI / 6.0).abs() < 1e-6 {
                    d.breaths.push(op.payload.to_vec());
                }
            }
            _ => {}
        }
    }
    d
}

/// The skins whose readings are type; 字景 (`glyph`, open keys in the pixel type) only breathes here.
const TYPE_SKINS: [&str; 4] = ["current", "pixel", "centenary", "rain_pond"];

fn source(name: &str) -> ThemeSource<'static> {
    static NONE: std::sync::OnceLock<ParamOverrides> = std::sync::OnceLock::new();
    match name {
        "rain_pond" => ThemeSource::Meow { source: RAIN_POND, params: NONE.get_or_init(ParamOverrides::default) },
        builtin => ThemeSource::Builtin(match builtin {
            "current" => "current",
            "pixel" => "pixel",
            "centenary" => "centenary",
            _ => "glyph",
        }),
    }
}

#[test]
fn the_reading_sits_at_the_caps_foot_under_the_raised_letter() {
    let l = layout();
    for name in TYPE_SKINS {
        let d = draw(source(name), &l);
        for (k, letter, reading) in [(&l.keys[0], "ㄅ", "b"), (&l.keys[1], "ㄆ", "p")] {
            let r = d.texts.iter().find(|t| t.text == reading).unwrap_or_else(|| panic!("{name}: no `{reading}`"));
            let g = d.texts.iter().find(|t| t.text == letter).unwrap_or_else(|| panic!("{name}: no `{letter}`"));
            // Centred across the cap, not in its top-right corner.
            assert!((r.x - (k.x + k.w / 2.0)).abs() < 1e-3, "{name}: `{reading}` at x {} on a cap from {} to {}", r.x, k.x, k.x + k.w);
            // On the line at the foot (the line box is 11 pt high, 2 pt above the bottom edge), at 9 pt.
            assert!(r.baseline > k.y + k.h - 13.0 && r.baseline <= k.y + k.h - 2.0, "{name}: `{reading}` baseline {}", r.baseline);
            assert!((r.size - 9.0).abs() < 1e-3, "{name}: `{reading}` at {} pt", r.size);
            // The letter above it, clear of the reading's line.
            assert!(g.baseline <= k.y + k.h - 13.0 + 1.0, "{name}: `{letter}` baseline {} reaches the reading", g.baseline);
            assert!(g.baseline < r.baseline);
        }
        // The swipe-tone mark keeps its corner.
        let e = &l.keys[3];
        let mark = d.texts.iter().find(|t| t.text == "ˊ").unwrap_or_else(|| panic!("{name}: no tone mark"));
        assert!(mark.x > e.x + e.w / 2.0 && mark.baseline < e.y + e.h / 2.0, "{name}: tone mark at ({}, {})", mark.x, mark.baseline);
    }
}

#[test]
fn the_readings_breathe_together_and_stand_still_where_ios_keeps_them_still() {
    for name in TYPE_SKINS.into_iter().chain(["glyph"]) {
        let d = draw(source(name), &layout());
        // One breath per reading on a cap that is not dimmed, all on one phase.
        assert_eq!(d.breaths.len(), 2, "{name}");
        assert!(d.breaths.windows(2).all(|w| w[0][12..] == w[1][12..]), "{name}: one phase (speed, amplitude, phase)");
        // 0.65 / 0.9 of the reading's ink at the start of a turn, all of it at half a turn (2 s), and back at 4 s.
        let alpha = |ms: f32| eval_anim_ambient(&d.breaths[0], &FrameState { clock_ms: ms, ..FrameState::default() }).expect("evaluates").alpha_mul;
        assert!((alpha(0.0) - 0.65 / 0.9).abs() < 1e-4 && (alpha(2000.0) - 1.0).abs() < 1e-4 && (alpha(4000.0) - 0.65 / 0.9).abs() < 1e-4, "{name}: {} {} {}", alpha(0.0), alpha(2000.0), alpha(4000.0));
        for (why, still) in [
            ("Reduce Motion", LayoutState { reduce_motion: true, ..layout() }),
            ("Increase Contrast", LayoutState { high_contrast: true, ..layout() }),
            ("lightweight effects", LayoutState { effects_tier: 0, ..layout() }),
        ] {
            assert!(draw(source(name), &still).breaths.is_empty(), "{name}: the readings breathe under {why}");
        }
    }
}

/// Android's own keys draw the readings still at 85 % of the legend's ink (`KeysView` `hintOpacity`, all of it when
/// opaque): told so, Core draws them so, and its list holds no ambient animation for them, so nothing keeps it redrawing.
#[test]
fn a_host_that_draws_its_readings_still_gets_them_still() {
    let still = LayoutState { pinyin_breathes: false, ..layout() };
    let without_readings = LayoutState {
        keys: layout().keys.into_iter().map(|k| KeyMetric { pinyin_hint: String::new(), ..k }).collect(),
        pinyin_breathes: false,
        ..layout()
    };
    for name in TYPE_SKINS {
        let d = draw(source(name), &still);
        assert!(d.breaths.is_empty(), "{name}");
        assert_eq!(d.ambients, draw(source(name), &without_readings).ambients, "{name}: an ambient animation for the readings");
        let rgba = |text: &str, d: &Drawn| d.texts.iter().find(|t| t.text == text).unwrap_or_else(|| panic!("{name}: no `{text}`")).rgba;
        let alpha = |c: u32| f32::from((c & 0xFF) as u8);
        // In the place a breathing host has them.
        let breathing = draw(source(name), &layout());
        for reading in ["b", "p"] {
            let (s, b) = (d.texts.iter().find(|t| t.text == reading).unwrap(), breathing.texts.iter().find(|t| t.text == reading).unwrap());
            assert_eq!((s.x, s.baseline, s.size), (b.x, b.baseline, b.size), "{name}: `{reading}`");
        }
        // The legend's own colour: the letter's run in it (a skin may lay a shade under the letter first).
        let legend = |reading: u32, d: &Drawn| {
            d.texts.iter().filter(|t| t.text == "ㄅ").map(|t| t.rgba).find(|c| c >> 8 == reading >> 8).unwrap_or_else(|| panic!("{name}: no letter in the reading's colour"))
        };
        let reading = rgba("b", &d);
        let letter = legend(reading, &d);
        assert!((alpha(reading) - alpha(letter) * 0.85).abs() <= 0.5, "{name}: {} of {}", alpha(reading), alpha(letter));
        for (why, full) in [("opaque", LayoutState { opaque: true, ..still.clone() }), ("Increase Contrast", LayoutState { high_contrast: true, ..still.clone() })] {
            let d = draw(source(name), &full);
            let reading = rgba("b", &d);
            assert_eq!(reading, legend(reading, &d), "{name}: all of the legend's ink when {why}");
        }
    }
}
