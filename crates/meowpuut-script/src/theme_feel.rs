//! The `feel`, `hint` and `env` blocks of `keyboard.theme` (docs/mew/FEEL-ENV.md): data the keyboard host reads
//! (THM `FEEL`, `HINT`) or picks from by its quantized environment, never code. This module is the one table of their
//! keys and words; `meowpuut-kdl` reads the lines into the theme model with it, and `theme_keys` lists the keys so a
//! key missing here is `E-KDL-001` in the site verifier too.

use crate::theme_keys::{Kdl, ThemeKey, Thm};

// `feel` lands in THM `FEEL`; `hint` (its own `HINT` section, derived with the model) and `env` picks ride `MODL`.
const fn feel(key: &'static str) -> ThemeKey {
    ThemeKey { key, kdl: Kdl::Draw, thm: Thm::Feel }
}

const fn draw(key: &'static str) -> ThemeKey {
    ThemeKey { key, kdl: Kdl::Draw, thm: Thm::Modl }
}

/// `feel { sound: … / haptic: … / cue: … }`
pub const FEEL: &[ThemeKey] = &[feel("sound"), feel("haptic"), feel("cue")];
/// `hint { rate: … / motion: … }`
pub const HINT: &[ThemeKey] = &[draw("rate"), draw("motion")];
/// `env { daypart night: … }`: the line's key is the axis; the rest of the head is the value.
pub const ENV: &[ThemeKey] = &[
    draw("daypart"),
    draw("season"),
    draw("weather"),
    draw("temp"),
    draw("battery"),
    draw("charging"),
    draw("festival"),
    draw("mode"),
    draw("field"),
];

/// An env axis: its `HINT.env_axes` bit, the `MKDEnv` field it reads and the words of its values (value `n` is
/// `values[n - 1]`; 0 is "unknown", which no pick matches).
#[derive(Clone, Copy, Debug)]
pub struct EnvAxis {
    pub key: &'static str,
    pub bit: u8,
    pub values: &'static [&'static str],
}

/// `festival` takes `1…N` (the host's festival index + 1): no names here, the date table is the host's.
pub const FESTIVAL_VALUES: u8 = 32;

pub const ENV_AXES: [EnvAxis; 9] = [
    EnvAxis { key: "daypart", bit: 0, values: &["dawn", "day", "dusk", "night"] },
    EnvAxis { key: "season", bit: 1, values: &["spring", "summer", "autumn", "winter"] },
    EnvAxis { key: "weather", bit: 2, values: &["clear", "cloudy", "rain", "snow", "storm", "fog", "wind"] },
    EnvAxis { key: "temp", bit: 3, values: &["cold", "mild", "hot"] },
    EnvAxis { key: "battery", bit: 4, values: &["low", "medium", "high", "full"] },
    EnvAxis { key: "charging", bit: 5, values: &["off", "on"] },
    EnvAxis { key: "festival", bit: 6, values: &[] },
    EnvAxis { key: "mode", bit: 7, values: &["letters", "zhuyin", "keypad", "symbols", "numpad"] },
    EnvAxis { key: "field", bit: 8, values: &["default", "search", "email", "url", "number"] },
];

/// The axis a line's key names.
#[must_use]
pub fn env_axis(key: &str) -> Option<&'static EnvAxis> {
    ENV_AXES.iter().find(|a| a.key == key)
}

/// The value code (`1…`) a word has on an axis; `charging` is off = 1 / on = 2 here, as `MKDEnv.power` bit0 + 1.
#[must_use]
pub fn env_value(axis: &EnvAxis, word: &str) -> Option<u8> {
    if axis.key == "festival" {
        return word.parse::<u8>().ok().filter(|n| (1..=FESTIVAL_VALUES).contains(n));
    }
    axis.values.iter().position(|v| *v == word).map(|i| i as u8 + 1)
}

/// `feel` cue events (MDL1 Trigger 2…8) by their words.
pub const CUE_EVENTS: [(&str, u8); 7] =
    [("anyKey", 2), ("letter", 3), ("space", 4), ("return", 5), ("delete", 6), ("pick", 7), ("mode", 8)];

/// Words that name a typing-derived value (`E-TNT-002` when a cue or pick reads one).
pub const TYPING_WORDS: [&str; 9] = ["energy", "wpm", "combo", "hit", "rand", "tapCount", "idleAge", "pressAge", "hitAge"];
