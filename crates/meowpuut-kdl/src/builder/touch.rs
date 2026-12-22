//! How a theme's own keys answer a touch (`keycap { touch / legend / popup }`, `rigs { puppet … }`): read from the
//! source, written as `POSE` and `RIG` (`MDL1.md` §3.9). Core's `drawlist::pose` does the moving.

use meowpuut_script::drawlist::pose::{self, Clip, KeyFeel, KeyPose, Moment, PartPose, Replay, RigOn, Rule, Spring, Track};
use meowpuut_script::drawlist::{ChangePose, Driver, LayerPose, Pose};

use super::cells::Cells;
use super::ugc::overrides::{is_valid_target, matches_key};
use super::ugc::{font_weight, parse_num_unit, parse_signed_frac, Words};
use super::*;

type Pair = (u32, u32);
type Point = (f32, f32);

/// What the theme asks for beyond the host's own keys. Built from a source only: a THM carries no per-key views either.
#[derive(Clone, Debug, Default)]
pub(crate) struct Touch {
    /// `touch:` lines in order: the keys each is for (`None` = all) and the press it ends with.
    feels: Vec<(Option<String>, KeyFeel)>,
    pub legend: Legend,
    pub popup: Option<Lifted>,
    /// `type { weight: A / B }`: the accent key's and the chosen word's.
    pub accent_weight: Option<u8>,
    /// `surface { chevron: line <pt> }`.
    pub chevron: Option<f32>,
    /// `surface { plate: fade }`: the chosen word's plate comes up in its new place, nothing slides.
    pub plate_fades: bool,
    /// One for each `puppet next` and the first; no more than a list may hold.
    pub puppets: Vec<Puppet>,
}

/// `legend:` words: how the letters are set into the cap.
#[derive(Clone, Debug, Default)]
pub(crate) struct Legend {
    /// The copy under each letter: its colour on a plain and on an accent key, and where it lies (light, dark). In the
    /// dark an accent key keeps the light offset, as its own ground stays light.
    under: Option<(Pair, Pair)>,
    by: [Point; 2],
    /// How far the letters go with the press.
    pub sink: Point,
    /// Letter spacing of words in CJK, of groups of Latin letters, and on the space bar.
    track: [f32; 3],
    /// Where the baseline lies below the middle, as shares of the size: all letters, and one lone lower-case letter.
    pub base: Option<Point>,
    /// The corner mark: size, distance of its middle from the right and from the top, colour (else the key's, softer).
    pub hint: Option<(f32, f32, f32, Option<Pair>)>,
    /// The legend's size over the host's: groups of letters, utility keys, the space bar and the accent key.
    size: Option<[f32; 4]>,
    /// Keys whose legend the view draws.
    hidden: Vec<String>,
    /// The colour the legend of these keys has while they are down; the last line for a key counts.
    pressed: Vec<(String, Pair)>,
    /// The weight of words on keys (groups of letters, utility keys, the space bar) in the light and in the dark.
    words: Option<(u8, u8)>,
    /// Return is lettered as any other key while the bar offers no words.
    quiet: bool,
    /// Everything Core sets lies on whole cells.
    pub cells: Option<Cells>,
    /// The chosen word's plate: how it stretches and thins on its way, its size and its turn when it is first laid down.
    plate: Option<[f32; 4]>,
    /// The ink of the tab that is open.
    tab: Option<Pair>,
}

impl Legend {
    pub(crate) fn pressed(&self, k: &KeyMetric, dark: bool) -> Option<u32> {
        let (_, c) = self.pressed.iter().rfind(|(t, _)| match t.as_str() {
            "letters" => k.role == KeyRole::Character,
            "words" => matches!(k.role, KeyRole::Word | KeyRole::WordOn | KeyRole::Tab | KeyRole::TabOn),
            t => matches_key(t, k),
        })?;
        Some(if dark { c.1 } else { c.0 })
    }

    /// The colour the legend of this key has at rest, where it is not the theme's.
    pub(crate) fn ink(&self, k: &KeyMetric, dark: bool) -> Option<u32> {
        self.tab.filter(|_| k.role == KeyRole::TabOn).map(|c| if dark { c.1 } else { c.0 })
    }

    pub(crate) fn weight(&self, k: &KeyMetric, dark: bool) -> Option<u8> {
        let several = matches!(k.role, KeyRole::Utility | KeyRole::Space | KeyRole::Tab | KeyRole::TabOn) || k.role == KeyRole::Character && k.label.chars().nth(1).is_some();
        self.words.filter(|_| several).map(|w| if dark { w.1 } else { w.0 })
    }

    pub(crate) fn rests(&self, k: &KeyMetric, layout: &LayoutState) -> bool {
        self.quiet && k.role == KeyRole::Accent && !has_active_candidates(layout)
    }

    pub(crate) fn scale(&self, k: &KeyMetric) -> f32 {
        let Some([group, utility, space, accent]) = self.size else { return 1.0 };
        match k.role {
            KeyRole::Character if k.label.len() > 1 && k.label.is_ascii() => group,
            KeyRole::Utility => utility,
            KeyRole::Space => space,
            KeyRole::Accent => accent,
            _ => 1.0,
        }
    }
}

/// `popup: head …`: the shape a held key lifts is `view popover`'s; this is its box, its letters and its timing.
#[derive(Clone, Debug)]
pub(crate) struct Lifted {
    w: f32,
    h: f32,
    gap: f32,
    /// Height and gap over the short keys of a wide screen.
    low: (f32, f32),
    size: f32,
    base: Point,
    /// Its letters, when they are not the legend's colour.
    ink: Option<Pair>,
    /// A key with a mark and Latin letters offers them one by one: size, step, padding and the first one's colour.
    spell: Option<(f32, f32, f32, Pair)>,
    /// Delay, enter and leave in ms, and the size it starts from about a point this far down the key.
    lift: [f32; 3],
    from: Point,
    root: f32,
    /// How far it comes up as it appears, pt.
    rise: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Puppet {
    channels: Vec<String>,
    states: Vec<String>,
    moments: Vec<String>,
    clips: Vec<String>,
    pub rig: pose::Rig,
}

fn bad(tok: &str) -> LineProblem {
    LineProblem::UnknownValue(tok.into())
}

fn num(w: &mut Words<'_>, what: &'static str) -> Result<f32, LineProblem> {
    let tok = w.value(what)?;
    parse_num_unit(tok).filter(|v| v.is_finite()).ok_or_else(|| bad(tok))
}

fn share(w: &mut Words<'_>, what: &'static str) -> Result<f32, LineProblem> {
    let tok = w.value(what)?;
    parse_signed_frac(tok).ok_or_else(|| bad(tok))
}

fn target(w: &mut Words<'_>, what: &'static str) -> Result<String, LineProblem> {
    let t = w.value(what)?;
    is_valid_target(t).then(|| t.to_string()).ok_or_else(|| bad(t))
}

fn point(w: &mut Words<'_>, what: &'static str) -> Result<Point, LineProblem> {
    Ok((num(w, what)?, num(w, what)?))
}

/// `name` is now `what`, also where a puppet before this one gave it another meaning.
fn put<T>(names: &mut Vec<String>, all: &mut Vec<T>, name: String, what: T) {
    if let Some(i) = names.iter().position(|n| *n == name) {
        all[i] = what;
    } else {
        names.push(name);
        all.push(what);
    }
}

fn place(names: &[String], tok: &str) -> Result<u8, LineProblem> {
    names.iter().position(|n| n == tok).map(|i| i as u8).ok_or_else(|| bad(tok))
}

impl Touch {
    /// `touch: [on <target>] in 55ms out 105ms wave 62ms …`: a line for some keys starts from the line for all.
    pub(crate) fn apply_feel(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        let target = match w.peek() {
            Some("on") => {
                w.next();
                Some(target(w, "on")?)
            }
            _ => None,
        };
        let mut f = self.feels.iter().rfind(|(t, _)| t.is_none()).map_or_else(KeyFeel::default, |(_, f)| *f);
        while let Some(word) = w.next() {
            match word {
                "in" => f.attack = num(w, "in")?.max(1.0),
                "out" => f.fall = num(w, "out")?.max(1.0),
                "wave" => f.wave = num(w, "wave")?.max(1.0),
                "latch" => f.latch = num(w, "latch")?,
                "hold" => (f.hold, f.hold_gain) = (num(w, "hold")?, num(w, "hold")?),
                "push" => f.push = point(w, "push")?,
                "swell" => f.swell = share(w, "swell")?,
                "reach" => (f.reach, f.falloff) = (num(w, "reach")?.max(1.0), num(w, "reach")?.max(1.0)),
                "margin" => f.margin = num(w, "margin")?,
                "lean" => f.lean = num(w, "lean")?,
                "finger" => f.finger = num(w, "finger")?,
                "pulse" => (f.pulse, f.pulse_ms) = (share(w, "pulse")?, num(w, "pulse")?.max(1.0)),
                "squash" => f.squash = share(w, "squash")?,
                other => return Err(bad(other)),
            }
        }
        self.feels.push((target, f));
        Ok(())
    }

    pub(crate) fn apply_legend(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        let l = &mut self.legend;
        match (w.peek(), &mut l.cells) {
            (Some("cells"), _) => {
                w.next();
                l.cells = Some(Cells::parse(w)?);
                return Ok(());
            }
            (Some("cut"), Some(cells)) => {
                w.next();
                return cells.cut(w);
            }
            _ => {}
        }
        while let Some(word) = w.next() {
            match word {
                "under" => {
                    let plain = w.hex_pair("under")?;
                    w.pick("under", &["accent"])?;
                    l.under = Some((plain, w.hex_pair("accent")?));
                }
                "by" => l.by = [point(w, "by")?, point(w, "by")?],
                "sink" => l.sink = point(w, "sink")?,
                "track" => l.track = [num(w, "track")?, num(w, "track")?, num(w, "track")?],
                "size" => l.size = Some([share(w, "size")?, share(w, "size")?, share(w, "size")?, share(w, "size")?]),
                "base" => l.base = Some((share(w, "base")?, share(w, "base")?)),
                "tab" => l.tab = Some(w.hex_pair("tab")?),
                "hint" => {
                    let (size, right, top) = (num(w, "hint")?, num(w, "hint")?, num(w, "hint")?);
                    let colour = if w.peek().is_some_and(|t| t.starts_with('#')) { Some(w.hex_pair("hint")?) } else { None };
                    l.hint = Some((size, right, top, colour));
                }
                "quiet" => l.quiet = true,
                "hide" => l.hidden.push(target(w, "hide")?),
                "pressed" => {
                    let t = w.value("pressed")?;
                    let t = if matches!(t, "letters" | "words") || is_valid_target(t) { t.to_string() } else { return Err(bad(t)) };
                    l.pressed.push((t, w.hex_pair("pressed")?));
                }
                "words" => {
                    let light = font_weight(w.value("words")?)?;
                    w.pick("words", &["/"])?;
                    l.words = Some((light, font_weight(w.value("words")?)?));
                }
                "plate" => l.plate = Some([share(w, "plate")?, share(w, "plate")?, share(w, "plate")?, num(w, "plate")?]),
                other => return Err(bad(other)),
            }
        }
        Ok(())
    }

    /// What follows `popup: head`.
    pub(crate) fn apply_head(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        let mut d = Lifted {
            w: num(w, "head")?,
            h: num(w, "head")?,
            gap: num(w, "head")?,
            low: (0.0, 0.0),
            size: 0.62,
            base: (0.35, 0.28),
            ink: None,
            spell: None,
            lift: [270.0, 130.0, 120.0],
            from: (1.0, 1.0),
            root: 0.5,
            rise: 0.0,
        };
        d.low = (d.h, d.gap);
        while let Some(word) = w.next() {
            match word {
                "low" => d.low = point(w, "low")?,
                "size" => d.size = share(w, "size")?,
                "base" => d.base = (share(w, "base")?, share(w, "base")?),
                "ink" => d.ink = Some(w.hex_pair("ink")?),
                "spell" => d.spell = Some((num(w, "spell")?, num(w, "spell")?, num(w, "spell")?, w.hex_pair("spell")?)),
                "lift" => d.lift = [num(w, "lift")?, num(w, "lift")?, num(w, "lift")?],
                "rise" => d.rise = num(w, "rise")?,
                "from" => (d.from, d.root) = ((share(w, "from")?, share(w, "from")?), share(w, "from")?),
                other => return Err(bad(other)),
            }
        }
        self.popup = Some(d);
        Ok(())
    }

    pub(crate) fn feel(&self, k: &KeyMetric) -> Option<KeyFeel> {
        let feel = self.feels.iter().rfind(|(t, _)| t.as_deref().is_none_or(|t| matches_key(t, k))).map(|(_, f)| *f)?;
        // A word or a tab lies flat in its panel: it moves nothing around it.
        let flat = matches!(k.role, KeyRole::Tab | KeyRole::Word);
        Some(if flat { KeyFeel { push: (0.0, 0.0), swell: 0.0, ..feel } } else { feel })
    }

    /// Whether the list will hold a `POSE`, so that everything written before it is already version 3.
    pub(crate) fn poses(&self) -> bool {
        !self.feels.is_empty() || !self.puppets.is_empty()
    }

    /// One line of a puppet in `rigs { … }`; `None` when the line is not one (a mechanical rig's). `puppet next` begins
    /// another one, which knows what the last one knows and answers to rules of its own.
    pub(crate) fn apply_puppet(&mut self, line: &str) -> Option<Result<(), LineProblem>> {
        let mut w = Words::new(line);
        let head = w.next().filter(|h| theme_keys::PUPPET_LINES.contains(h))?;
        if self.puppets.is_empty() {
            self.puppets.push(Puppet::default());
        }
        if head == "puppet" && w.peek() == Some("next") {
            if self.puppets.len() == pose::RIGS_MAX {
                return Some(Err(bad("more than 8 puppets")));
            }
            let mut p = self.puppets[self.puppets.len() - 1].clone();
            p.rig.rules.clear();
            self.puppets.push(p);
            return Some(Ok(()));
        }
        self.puppets.last_mut().map(|p| p.line(head, &mut w))
    }

    pub(crate) fn hides(&self, k: &KeyMetric) -> bool {
        self.legend.hidden.iter().any(|t| matches_key(t, k))
    }
}

impl Puppet {
    fn line(&mut self, head: &str, w: &mut Words<'_>) -> Result<(), LineProblem> {
        match head {
            "puppet" => match w.pick("puppet", &["channels", "states", "shift", "spring"])? {
                "channels" => {
                    *self = Self::default();
                    while let Some(name) = w.next() {
                        self.channels.push(name.to_string());
                    }
                    if self.channels.len() > pose::RIG_CHANNELS {
                        return Err(bad("more than 12 channels"));
                    }
                }
                "states" => {
                    while let Some(name) = w.next() {
                        self.states.push(name.to_string());
                    }
                }
                "spring" => {
                    let channel = place(&self.channels, w.value("spring")?)?;
                    let (k, c) = point(w, "spring")?;
                    self.rig.springs.retain(|s| s.channel != channel);
                    self.rig.springs.push(Spring { channel, k, c });
                }
                _ => {
                    self.rig.shift_ms = num(w, "shift")?;
                    w.pick("shift", &["via"])?;
                    self.rig.via = place(&self.states, w.value("via")?)?;
                    w.pick("shift", &["shut"])?;
                    self.rig.shut = place(&self.states, w.value("shut")?)?;
                }
            },
            "moment" => {
                let name = w.value("moment")?.to_string();
                let mut m = Moment { state: place(&self.states, w.value("moment")?)?, ..Moment::default() };
                while let Some(channel) = w.next() {
                    m.at[usize::from(place(&self.channels, channel)?)] = num(w, "moment")?;
                }
                put(&mut self.moments, &mut self.rig.moments, name, m);
            }
            "clip" => {
                let name = w.value("clip")?.to_string();
                let mut clip = Clip { ms: num(w, "clip")? as u16, replay: Replay::default(), tracks: Vec::new() };
                if let Some((_, replay)) = [("always", Replay::Always), ("once", Replay::Never)].into_iter().find(|r| w.peek() == Some(r.0)) {
                    w.next();
                    clip.replay = replay;
                }
                while let Some(tok) = w.next() {
                    if let Some((ms, value)) = tok.split_once(':') {
                        let track = clip.tracks.last_mut().ok_or_else(|| bad(tok))?;
                        let value = match value {
                            "-" => -1.0,
                            v if usize::from(track.channel) == pose::RIG_CHANNELS => f32::from(place(&self.states, v)?),
                            v => v.parse().map_err(|_| bad(tok))?,
                        };
                        track.keys.push((ms.parse().map_err(|_| bad(tok))?, value));
                    } else {
                        let channel = if tok == "state" { pose::RIG_CHANNELS as u8 } else { place(&self.channels, tok)? };
                        clip.tracks.push(Track { channel, keys: Vec::new() });
                    }
                }
                put(&mut self.clips, &mut self.rig.clips, name, clip);
            }
            _ => self.rule(w)?,
        }
        Ok(())
    }

    fn rule(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        const EVENTS: [(&str, RigOn); 7] =
            [("key", RigOn::Key), ("pick", RigOn::Pick), ("delete", RigOn::Delete), ("quiet", RigOn::Quiet), ("every", RigOn::Every), ("settle", RigOn::Settle), ("words", RigOn::Words)];
        let tok = w.value("on")?;
        let on = EVENTS.iter().find(|e| e.0 == tok).ok_or_else(|| bad(tok))?.1;
        let none = PartPose::NONE;
        let mut r = Rule { on, when: none, to: none, clip: none, alt: none, times: 0, a: 0.0, b: 0.0, p: 1.0 };
        match on {
            RigOn::Quiet => {
                r.a = num(w, "quiet")?;
                r.when = place(&self.moments, w.value("quiet")?)?;
                r.to = place(&self.moments, w.value("quiet")?)?;
                if let Some(clip) = w.next() {
                    r.clip = place(&self.clips, clip)?;
                }
            }
            RigOn::Every => {
                (r.a, r.b) = point(w, "every")?;
                r.when = place(&self.moments, w.value("every")?)?;
                r.clip = place(&self.clips, w.value("every")?)?;
                r.p = share(w, "every")?;
                r.alt = place(&self.clips, w.value("every")?)?;
            }
            RigOn::Settle => {
                r.clip = place(&self.clips, w.value("settle")?)?;
                r.times = num(w, "settle")? as u8;
            }
            _ => {
                r.to = place(&self.moments, w.value("on")?)?;
                r.clip = place(&self.clips, w.value("on")?)?;
                while let Some(tok) = w.next() {
                    if tok == "within" {
                        r.a = num(w, "within")?;
                    } else {
                        r.alt = place(&self.clips, tok)?;
                    }
                }
            }
        }
        self.rig.rules.push(r);
        Ok(())
    }
}

// ---- writing ---------------------------------------------------------------------------------------------------

/// Opens key `index`'s scope's `POSE`; false when the theme leaves the press to `ANIM_KEY`.
pub(crate) fn emit_feel(enc: &mut Encoder, tm: &ThemeModel, index: usize, k: &KeyMetric) -> bool {
    let Some(feel) = tm.touch.feel(k) else { return false };
    enc.pose(&Pose::Key(KeyPose { key: index as u16, rect: [k.x, k.y, k.w, k.h], feel }))
}

/// Opens the scope the legend of key `index` goes down in; the caller pops it when true.
pub(crate) fn open_sink(enc: &mut Encoder, tm: &ThemeModel, index: usize, k: &KeyMetric) -> bool {
    if let Some(c) = &tm.touch.legend.cells {
        return c.open_steps(enc, index, k);
    }
    if tm.touch.legend.sink == (0.0, 0.0) || !tm.touch.poses() || !enc.push() {
        return false;
    }
    enc.pose(&Pose::Layer(LayerPose { shift: tm.touch.legend.sink, ..LayerPose::new(index as u16, Driver::Press, (0.0, 0.0)) }))
}

/// Opens the scope of a legend that shows only while key `index` is up (`alpha` 1 to 0) or down (0 to 1).
pub(crate) fn open_tone(enc: &mut Encoder, index: usize, alpha: (f32, f32)) -> bool {
    enc.push() && enc.pose(&Pose::Layer(LayerPose { alpha, ..LayerPose::new(index as u16, Driver::Press, (0.0, 0.0)) }))
}

/// Text set as the theme's `legend:` line says: its own baseline, spacing and the copy under it. `false` when the theme
/// says nothing about them and the caller sets it as ever.
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_text(enc: &mut Encoder, tm: &ThemeModel, dark: bool, text: &str, x: f32, cy: f32, size: f32, ink: u32, weight: u8, accent: bool, space: bool) -> bool {
    let l = &tm.touch.legend;
    if let (Some(_), Some((plain, on_accent))) = (l.base, l.under) {
        let pick = |c: Pair| if dark { c.1 } else { c.0 };
        let (colour, by) = if accent { (pick(on_accent), l.by[0]) } else { (pick(plain), l.by[usize::from(dark)]) };
        set_once(enc, tm, text, x + by.0, cy + by.1, size, colour, weight, space);
    }
    set_once(enc, tm, text, x, cy, size, ink, weight, space)
}

/// [`set_text`] without the copy under it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn set_once(enc: &mut Encoder, tm: &ThemeModel, text: &str, x: f32, cy: f32, size: f32, ink: u32, weight: u8, space: bool) -> bool {
    let l = &tm.touch.legend;
    let Some((all, low)) = l.base else { return false };
    let mut chars = text.chars();
    let lone_low = matches!((chars.next(), chars.next()), (Some('a'..='z'), None));
    let spacing = match (text.chars().nth(1).is_some(), space) {
        (false, _) => 0.0,
        (_, true) => l.track[2],
        _ if text.is_ascii() => l.track[1],
        _ => l.track[0],
    };
    enc.text_spaced(text, x, cy + size * if lone_low { low } else { all }, size, ink, 1, 0, weight, tm.font_family, false, spacing);
    true
}

impl Lifted {
    /// What the key offers, in the order it is written: its mark and its letters, or its legend.
    fn offers(&self, k: &KeyMetric, label: &str) -> Vec<String> {
        if self.spell.is_some() && !k.hint.is_empty() && label.len() > 1 && label.is_ascii() {
            return k.hint.chars().chain(label.to_lowercase().chars()).map(String::from).collect();
        }
        vec![label.to_string()]
    }

    /// The head over key `k`: above it, inside the view. With `cell` the theme's numbers are whole cells.
    pub(crate) fn head(&self, k: &KeyMetric, (view_w, view_h): (f32, f32), cell: Option<f32>) -> [f32; 4] {
        if let Some(c) = cell {
            let left = ((k.w / c - self.w) * 0.5).floor() * c;
            let (lo, hi) = (((2.0 * c - k.x) / c).ceil() * c, ((view_w - (self.w + 2.0) * c - k.x) / c).floor() * c);
            return [k.x + left.min(hi).max(lo), k.y - (self.h + self.gap) * c, self.w * c, self.h * c];
        }
        let n = self.offers(k, &k.label).len() as f32;
        let w = self.spell.filter(|_| n > 1.0).map_or(self.w, |(_, step, pad, _)| n * step + pad);
        let (h, gap) = if view_w > 2.0 * view_h { self.low } else { (self.h, self.gap) };
        [(k.x + k.w * 0.5 - w * 0.5).clamp(4.0, (view_w - w - 4.0).max(4.0)), (k.y - h - gap).max(3.0), w, h]
    }
}

/// The lifted shape of the key held down: `view popover`, then what the key offers. False when the theme has none.
pub(crate) fn emit_drop(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, index: u16, k: &KeyMetric) -> bool {
    let Some(d) = &tm.touch.popup else { return false };
    let lifts = k.role == KeyRole::Character;
    // A view that draws nothing for a key lifts nothing from it, its letter neither.
    let (Some(view), true) = (tm.popover_views.get(usize::from(index)).filter(|v| v.len() > meowpuut_script::drawlist::HEADER_LEN), lifts) else { return true };
    if !enc.push() {
        return true;
    }
    let root = (k.x + k.w * 0.5, k.y + k.h * d.root);
    let [delay, enter, leave] = d.lift;
    // It is whole before it stands at its full height.
    let pose = LayerPose { alpha: (0.0, 2.2), from: d.from, delay, enter, leave, shift: (0.0, -d.rise), ..LayerPose::new(index, Driver::Lift, root) };
    if d.rise != 0.0 {
        enc.translate(0.0, d.rise);
    }
    if enc.pose(&Pose::Layer(pose)) && enc.append_list(view).is_ok() {
        let label = cased_label(tm, k);
        let offers = d.offers(k, &label);
        let cells = tm.touch.legend.cells.as_ref();
        let [x, y, w, h] = d.head(k, (layout.view_w, layout.view_h), cells.map(|c| c.cell));
        let pick = |c: Pair| if layout.dark { c.1 } else { c.0 };
        let key_ink = d.ink.map_or(pal.key_text, pick);
        if let Some(cells) = cells {
            let lifted = KeyMetric { x, y, w, h, role: KeyRole::Panel, hint: String::new(), ..k.clone() };
            cells.legend(enc, &lifted, &label, key_ink, layout.dark);
            enc.pop();
            return true;
        }
        let (size, step, pad, first) = match d.spell.filter(|_| offers.len() > 1) {
            Some((size, step, pad, first)) => (size, step, pad, pick(first)),
            None => (h * d.size, w, 0.0, key_ink),
        };
        let weight = tm.font_weight.unwrap_or(1);
        let under = tm.touch.legend.under.map(|(plain, _)| (pick(plain), tm.touch.legend.by[0]));
        let copies = under.into_iter().map(|(c, by)| (Some(c), by)).chain([(None, (0.0, 0.0))]);
        for (colour, by) in copies {
            for (i, text) in offers.iter().enumerate() {
                let short = text.len() == 1 && "acegmnopqrsuvwxyz".contains(text.as_str());
                let base = y + h * 0.5 + size * if short { d.base.1 } else { d.base.0 };
                let ink = colour.unwrap_or(if i == 0 { first } else { key_ink });
                enc.text_spaced(text, x + pad * 0.5 + step * (i as f32 + 0.5) + by.0, base + by.1, size, ink, 1, 0, weight, tm.font_family, false, 0.0);
            }
        }
    }
    enc.pop();
    true
}

/// The candidates' words fade in with a new row, and the chosen one's plate goes to its new place.
const ROW_MS: f32 = 170.0;
const SLOT_WORDS: u16 = 0;
const SLOT_PLATE: u16 = 1;

/// Opens the scope of a part of the bar that `hash` names; the caller pops it when true.
fn open_change(enc: &mut Encoder, pose: ChangePose) -> bool {
    enc.push() && enc.pose(&Pose::Change(pose))
}

/// The scope of the row's words: they fade in when they are others.
pub(crate) fn open_words(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState) -> bool {
    if !tm.touch.poses() || !has_active_candidates(layout) {
        return false;
    }
    let mut hash = 0x811C_9DC5u32;
    for b in layout.candidates.iter().filter(|c| !in_panel(layout, c)).flat_map(|c| c.text.bytes().chain([0])) {
        hash = (hash ^ u32::from(b)).wrapping_mul(16_777_619);
    }
    let (ms, alpha_from) = if tm.touch.legend.cells.is_some() { (1.0, 1.0) } else { (ROW_MS, 0.35) };
    open_change(enc, ChangePose { slot: SLOT_WORDS, hash, centre: (0.0, 0.0), w: 0.0, ms, stretch: 0.0, squash: 0.0, alpha_from, laid: (1.0, 0.0) })
}

/// The key a word lying in the panel is pressed by.
pub(crate) fn word_key(layout: &LayoutState, c: &CandidateItem) -> Option<usize> {
    let (cx, cy) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    let on = |k: &KeyMetric| matches!(k.role, KeyRole::Word | KeyRole::WordOn) && (k.x..k.x + k.w).contains(&cx) && (k.y..k.y + k.h).contains(&cy);
    layout.keys.iter().position(on)
}

/// Opens the scope of a word lying in the panel: it goes with its own key, down (`to` the theme's sink) or away.
pub(crate) fn open_word(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, c: &CandidateItem, pose: impl FnOnce(LayerPose) -> LayerPose) -> bool {
    let (cx, cy) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    match word_key(layout, c) {
        Some(i) if tm.touch.poses() && enc.push() => enc.pose(&Pose::Layer(pose(LayerPose::new(i as u16, Driver::Press, (cx, cy))))),
        _ => false,
    }
}

/// The chosen word's plate, `view pill`. False when the theme has no such view. `rolls`: it goes to its place from where it was.
pub(crate) fn emit_plate(enc: &mut Encoder, tm: &ThemeModel, plate: Option<&Vec<u8>>, c: &CandidateItem, rolls: bool) -> bool {
    let Some(view) = plate else { return false };
    if !rolls {
        if enc.push() {
            enc.translate(c.x, c.y);
            enc.append_list(view).expect("a view's list comes from our own encoder");
            enc.pop();
        }
        return true;
    }
    let centre = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    let pose = if tm.touch.plate_fades {
        ChangePose { slot: SLOT_PLATE, hash: c.x.to_bits(), centre, w: 0.0, ms: ROW_MS, stretch: 0.0, squash: 0.0, alpha_from: 0.0, laid: (1.0, 0.0) }
    } else {
        let [stretch, squash, size, turn] = tm.touch.legend.plate.unwrap_or([0.22, 0.12, 1.0, 0.0]);
        ChangePose { slot: SLOT_PLATE, hash: 0, centre, w: c.w, ms: ROW_MS, stretch, squash, alpha_from: 1.0, laid: (size, turn) }
    };
    if open_change(enc, pose) {
        enc.translate(c.x, c.y);
        enc.append_list(view).expect("a view's list comes from our own encoder");
        enc.pop();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_head_measured_in_cells_lies_on_the_keys_cells_and_inside_the_view() {
        let mut touch = Touch::default();
        touch.apply_head(&mut Words::new("25 21 1")).unwrap();
        let (cell, head) = (2.0, touch.popup.unwrap());
        for x in [3.0, 101.0, 355.0] {
            let k = KeyMetric {
                id: String::new(), label: "g".into(), hint: String::new(), pinyin_hint: String::new(), x, y: 100.0, w: 42.0, h: 46.0,
                corner_radius: 0.0, row: 1, col: 4, role: KeyRole::Character, icon_id: 0, has_menu_dot: false, dimmed: false, label_pt: 0.0,
            };
            let [hx, y, w, h] = head.head(&k, (400.0, 300.0), Some(cell));
            assert_eq!([y, w, h], [56.0, 50.0, 42.0]);
            assert_eq!(((hx - x) / cell).fract(), 0.0);
            assert!(hx >= 2.0 * cell && hx + w <= 400.0 - 2.0 * cell, "{hx}");
        }
    }
}
