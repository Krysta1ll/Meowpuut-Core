//! The `feel`, `hint` and `env` blocks (`meowpuut_script::theme_feel`, docs/mew/FEEL-ENV.md) read into the model:
//! sounds, haptics and their cues (THM `FEEL`), what the theme says for `HINT`, and the tones an env value picks.

use meowpuut_script::theme_feel::{env_axis, env_value, CUE_EVENTS, TYPING_WORDS};

use super::super::model::{AssetRef, Cue, EnvPick, HapticSeg, Sound, PALETTE_GROUPS};
use super::*;

/// THM.md §5.2.
/// `PALETTE_GROUPS` index of `accent`.
const ACCENT_GROUP: u8 = 4;
const MAX_SOUNDS: usize = 20;
const MAX_HAPTICS: usize = 8;
const MAX_CUES: usize = 64;
const MAX_SEGMENTS: usize = 16;
/// Every pattern ≤ 2 s; the ones a key plays ≤ 100 ms (checked at the cue).
const MAX_PATTERN_S: f32 = 2.0;
const KEY_PATTERN_S: f32 = 0.1;

/// A whole number below 255 (255 is the "none" sentinel): a cue's `sound N` / `haptic N`. `-1`, `1.9` and `300` are
/// refused, not turned into another index.
fn index(w: &mut Words<'_>, after: &'static str) -> Result<u8, LineProblem> {
    let tok = w.value(after)?;
    tok.parse::<u8>().ok().filter(|n| *n != 0xFF).ok_or_else(|| LineProblem::UnknownValue(tok.into()))
}

fn reject(code: Code, why: impl Into<String>) -> LineProblem {
    LineProblem::Rejected(code, why.into())
}

/// A word that names a typing-derived value cannot steer a cue or an env pick (`E-TNT-002`, LANGUAGE.md §8.1).
fn no_typing(line: &str) -> Result<(), LineProblem> {
    match line.split(|c: char| !c.is_alphanumeric()).find(|w| TYPING_WORDS.contains(w)) {
        Some(w) => Err(reject(Code::ETnt002, format!("`{w}` is derived from typing; a cue or an env pick reads only the event, the key role and the environment"))),
        None => Ok(()),
    }
}

/// `snd:<64 hex>`: the sha-256 of a sound file; its size is the compiler's to fill in from the host's list.
fn sound_sha(tok: &str) -> Option<[u8; 32]> {
    let hex = tok.strip_prefix("snd:")?;
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

impl ThemeModel {
    /// `sound: snd:<hex> [gain <0..1>]`
    pub(crate) fn apply_sound(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        let id = w.value("sound")?;
        let sha256 = sound_sha(id).ok_or_else(|| LineProblem::UnknownValue(id.into()))?;
        let mut gain = 1.0;
        if w.peek() == Some("gain") {
            w.next();
            gain = w.frac("gain")?;
        }
        if self.feel.sounds.len() == MAX_SOUNDS {
            return Err(LineProblem::UnknownValue(format!("a {}st sound (max {MAX_SOUNDS})", MAX_SOUNDS + 1)));
        }
        let asset = match self.assets.iter().position(|a| a.kind == 1 && a.sha256 == sha256) {
            Some(i) => i,
            None => {
                self.assets.push(AssetRef { kind: 1, slot: 0, byte_len: 0, w_px: 0, h_px: 0, sha256 });
                self.assets.len() - 1
            }
        };
        self.feel.sounds.push(Sound { asset: asset as u16, gain });
        Ok(())
    }

    /// `haptic: (tap|buzz) <at s> <strength 0..1> <sharp 0..1> <dur s> …`, at most 16 segments.
    pub(crate) fn apply_haptic(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        let mut segs = Vec::new();
        while let Some(kind) = w.next() {
            let kind = match kind {
                "tap" => 0,
                "buzz" => 1,
                other => return Err(LineProblem::UnknownValue(other.into())),
            };
            let (at, strength, sharp, dur) = (w.num("haptic")?, w.frac("haptic")?, w.frac("haptic")?, w.num("haptic")?);
            if at < 0.0 || dur < 0.0 || !at.is_finite() || !dur.is_finite() {
                return Err(LineProblem::UnknownValue(format!("{at} {dur}")));
            }
            segs.push(HapticSeg { at, kind, strength, sharp, dur });
        }
        let end = segs.iter().map(|s| s.at + s.dur).fold(0.0f32, f32::max);
        if segs.is_empty() || segs.len() > MAX_SEGMENTS || end > MAX_PATTERN_S || self.feel.haptics.len() == MAX_HAPTICS {
            return Err(LineProblem::UnknownValue(format!("{} segments ending at {end} s", segs.len())));
        }
        self.feel.haptics.push(segs);
        Ok(())
    }

    /// `cue: <event> [role character|utility|accent|space] [sound N] [haptic N] [volume P%] [pitch fixed|penta]`;
    /// `N` counts the block's `sound:` / `haptic:` lines from 0.
    pub(crate) fn apply_cue(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        no_typing(w.rest)?;
        let name = w.value("cue")?;
        let event = CUE_EVENTS.iter().find(|(n, _)| *n == name).map(|&(_, e)| e).ok_or_else(|| LineProblem::UnknownValue(name.into()))?;
        let mut cue = Cue { event, role: 0xFF, sound: 0xFF, haptic: 0xFF, volume: 255, pitch: 0 };
        while let Some(word) = w.next() {
            match word {
                "role" => {
                    cue.role = match w.value("role")? {
                        "character" => 0,
                        "utility" => 1,
                        "accent" => 2,
                        "space" => 3,
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
                "sound" => cue.sound = index(w, "sound")?,
                "haptic" => cue.haptic = index(w, "haptic")?,
                "volume" => cue.volume = (w.frac("volume")? * 255.0).round() as u8,
                "pitch" => cue.pitch = u8::from(w.pick("pitch", &["fixed", "penta"])? == "penta"),
                other => return Err(LineProblem::UnknownValue(other.into())),
            }
        }
        if self.feel.cues.len() == MAX_CUES {
            return Err(LineProblem::UnknownValue(format!("a {}th cue (max {MAX_CUES})", MAX_CUES + 1)));
        }
        self.feel.cues.push(cue);
        Ok(())
    }

    /// After the block: cues name sounds and haptics that exist, and a key's haptic is short (THM.md §5.2).
    pub(crate) fn check_feel(&self) -> Result<(), LineProblem> {
        for c in &self.feel.cues {
            if c.sound != 0xFF && usize::from(c.sound) >= self.feel.sounds.len() {
                return Err(LineProblem::UnknownValue(format!("sound {} (the block has {})", c.sound, self.feel.sounds.len())));
            }
            if c.haptic != 0xFF {
                let h = self.feel.haptics.get(usize::from(c.haptic)).ok_or_else(|| LineProblem::UnknownValue(format!("haptic {}", c.haptic)))?;
                let end = h.iter().map(|s| s.at + s.dur).fold(0.0f32, f32::max);
                if end > KEY_PATTERN_S {
                    return Err(LineProblem::UnknownValue(format!("haptic {} runs {end} s; a cue's pattern is at most {KEY_PATTERN_S} s", c.haptic)));
                }
            }
        }
        Ok(())
    }

    /// `hint { rate: 30|60  motion: live }`
    pub(crate) fn apply_hint_line(&mut self, w: &mut Words<'_>, key: &str) -> Result<(), LineProblem> {
        match key {
            "rate" => self.hint.rate_hz = w.pick("rate", &["30", "60"])?.parse().expect("30 or 60"),
            // The compiler derives `event`/`live`; an author can only ask for `live` (a hint the derivation cannot see).
            _ => {
                w.pick("motion", &["live"])?;
                self.hint.motion = Some(1);
            }
        }
        Ok(())
    }
}

/// One `env` line, kept until the theme's own palettes are known: `daypart night: bar #… ink #…`.
pub(crate) struct EnvLine {
    pub axis: u8,
    pub value: u8,
    pub group: u8,
    /// A `keys` line that also sets `accent`: the pick owns the accent group too.
    pub with_accent: bool,
    pub rest: String,
}

/// `<axis> <value>: <palette key> <words>`; `line` is the whole expanded line.
pub(crate) fn env_line(line: &str) -> Result<EnvLine, LineProblem> {
    no_typing(line)?;
    let (head, rest) = line.split_once(':').ok_or(LineProblem::NoKey)?;
    let mut h = head.split_whitespace();
    let key = h.next().ok_or(LineProblem::NoKey)?;
    let axis = env_axis(key).ok_or_else(|| LineProblem::UnknownKey(key.into()))?;
    let word = h.next().ok_or(LineProblem::MissingValue("env value"))?;
    let value = env_value(axis, word).ok_or_else(|| LineProblem::UnknownValue(word.into()))?;
    if let Some(extra) = h.next() {
        return Err(LineProblem::UnknownValue(extra.into()));
    }
    let rest = rest.trim();
    let group_key = rest.split_whitespace().next().ok_or(LineProblem::MissingValue("palette key"))?;
    let group = PALETTE_GROUPS.iter().position(|g| *g == group_key).ok_or_else(|| LineProblem::UnknownValue(group_key.into()))?;
    let with_accent = group_key == "keys" && rest.split_whitespace().any(|w| w == "accent");
    Ok(EnvLine { axis: axis.bit, value, group: group as u8, with_accent, rest: rest.to_string() })
}

impl TonePalette {
    /// Takes the fields of palette group `group` from `src`.
    pub(crate) fn take_group(&mut self, src: &TonePalette, group: u8) {
        match PALETTE_GROUPS[usize::from(group)] {
            "deck" => {
                self.deck.clone_from(&src.deck);
                self.deck_angle_deg = src.deck_angle_deg;
            }
            "bar" => {
                self.bar_bg = src.bar_bg;
                self.ink = src.ink;
                self.ink_sec = src.ink_sec;
            }
            "pill" => {
                self.pill_top = src.pill_top;
                self.pill_bot = src.pill_bot;
                self.pill_text = src.pill_text;
                self.pill_rim = src.pill_rim;
            }
            "keys" => {
                self.key_char = src.key_char;
                self.key_char_bot = src.key_char_bot;
                self.key_util = src.key_util;
                self.key_util_bot = src.key_util_bot;
                self.key_space = src.key_space;
                self.key_sheen = src.key_sheen;
                self.balloon = src.balloon;
                self.balloon_edge = src.balloon_edge;
                self.key_edge = src.key_edge;
                self.key_text = src.key_text;
                self.key_border = src.key_border;
                self.key_pressed = src.key_pressed;
            }
            "accent" => {
                self.accent = src.accent;
                self.accent_bot = src.accent_bot;
            }
            _ => self.wash = src.wash,
        }
    }
}

impl ThemeModel {
    /// Builds the picks from the collected `env` lines once the theme's own palettes are final. One group depends
    /// on one axis (`E-ENV-001`); lines of one (axis, value) make one pick.
    pub(crate) fn build_env_picks(&mut self, lines: Vec<(String, EnvLine)>) -> Result<(), (String, LineProblem)> {
        let mut owner: [Option<u8>; PALETTE_GROUPS.len()] = [None; PALETTE_GROUPS.len()];
        for (text, l) in &lines {
            for group in std::iter::once(l.group).chain(l.with_accent.then_some(ACCENT_GROUP)) {
                let slot = &mut owner[usize::from(group)];
                match *slot {
                    Some(axis) if axis != l.axis => {
                        let why = format!("`{}` is picked by two env axes; one field depends on at most one", PALETTE_GROUPS[usize::from(group)]);
                        return Err((text.clone(), reject(Code::EEnv001, why)));
                    }
                    _ => *slot = Some(l.axis),
                }
            }
        }
        for (text, l) in lines {
            let at = self.env_picks.iter().position(|p| p.axis == l.axis && p.value == l.value);
            let at = at.unwrap_or_else(|| {
                self.env_picks.push(EnvPick { axis: l.axis, value: l.value, groups: Vec::new(), light: self.light.clone(), dark: self.dark.clone() });
                self.env_picks.len() - 1
            });
            let pick = &mut self.env_picks[at];
            let mut key_words = Words::new(&l.rest);
            let key = key_words.value("env").map_err(|p| (text.clone(), p))?.to_string();
            let mut again = key_words.clone();
            pick.light.apply_line(&mut key_words, &key).and_then(|()| key_words.finish()).map_err(|p| (text.clone(), p))?;
            pick.dark.apply_line(&mut again, &key).map_err(|p| (text.clone(), p))?;
            for group in std::iter::once(l.group).chain(l.with_accent.then_some(ACCENT_GROUP)) {
                if !pick.groups.contains(&group) {
                    pick.groups.push(group);
                }
            }
            self.hint.env_axes |= 1 << l.axis;
        }
        Ok(())
    }
}
