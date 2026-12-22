//! The theme's words read into a [`ThemeModel`]: the expanded `keyboard.theme` blocks (Mew, and `@meow <=6.0`
//! through the same expansion) block by block, and the line reader every block shares.

use super::*;

mod deck;
mod feel;
mod keys;
pub(crate) mod overrides;
mod plain;


pub(crate) fn parse_hex(tok: &str) -> Option<u32> {
    let hex = tok.trim().strip_prefix('#')?;
    match hex.len() {
        6 => {
            let rgb = u32::from_str_radix(hex, 16).ok()?;
            Some((rgb << 8) | 0xFF)
        }
        8 => u32::from_str_radix(hex, 16).ok(),
        _ => None,
    }
}

pub(crate) fn parse_num_unit(tok: &str) -> Option<f32> {
    let s = tok
        .trim()
        .trim_end_matches("deg")
        .trim_end_matches("rad")
        .trim_end_matches("pt")
        .trim_end_matches("px")
        .trim_end_matches("ms")
        .trim_end_matches('%')
        .trim_end_matches('x');
    s.parse::<f32>().ok()
}

pub(crate) fn parse_pct_or_frac(tok: &str) -> Option<f32> {
    if let Some(p) = tok.trim().strip_suffix('%') {
        p.parse::<f32>().ok().map(|v| (v * 0.01).clamp(0.0, 1.0))
    } else {
        parse_num_unit(tok).map(|v| if v > 1.0 { (v * 0.01).clamp(0.0, 1.0) } else { v.clamp(0.0, 1.0) })
    }
}

/// A signed fraction: `-10%` is -0.1, `0.1` is 0.1, a bare number past ±2 is a percent (as [`parse_strength`]).
pub(crate) fn parse_signed_frac(tok: &str) -> Option<f32> {
    if let Some(p) = tok.trim().strip_suffix('%') {
        return p.parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v / 100.0);
    }
    let v = parse_num_unit(tok).filter(|v| v.is_finite())?;
    Some(if v.abs() > 2.0 { v / 100.0 } else { v })
}

/// A strength or size factor: `80%` is 0.8, `1.2x` or `1.2` is 1.2, a bare number over 2 is a percent.
pub(crate) fn parse_strength(tok: &str) -> Option<f32> {
    let v = if let Some(p) = tok.trim().strip_suffix('%') { p.parse::<f32>().ok()? * 0.01 } else {
        let v = parse_num_unit(tok)?;
        if v > 2.0 { v * 0.01 } else { v }
    };
    Some(v.clamp(0.0, 2.0))
}

pub(crate) fn font_family(name: &str) -> Result<u8, LineProblem> {
    match name {
        "system" => Ok(0), "rounded" => Ok(1), "serif" => Ok(2), "mono" => Ok(3), "pixel" => Ok(4),
        other => Err(LineProblem::UnknownValue(other.into())),
    }
}

/// `TEXT` weights: 0 light, 1 regular, 2 medium, 3 semibold, 4 bold.
pub(crate) fn font_weight(name: &str) -> Result<u8, LineProblem> {
    match name {
        "light" => Ok(0), "regular" => Ok(1), "medium" => Ok(2), "semibold" => Ok(3), "bold" => Ok(4),
        other => Err(LineProblem::UnknownValue(other.into())),
    }
}

pub(crate) fn legend_case(name: &str) -> Result<LegendCase, LineProblem> {
    match name {
        "auto" => Ok(LegendCase::Auto), "alwaysUpper" => Ok(LegendCase::Upper), "alwaysLower" => Ok(LegendCase::Lower),
        other => Err(LineProblem::UnknownValue(other.into())),
    }
}

pub(crate) fn scene_name_index(name: &str) -> Option<usize> {
    match name {
        "hills" | "mountain" => Some(0),
        "sea" => Some(1),
        "street" => Some(2),
        "bamboo" => Some(3),
        "snow" => Some(4),
        "moon" => Some(5),
        "fuji" => Some(6),
        "hong-kong" | "hongkong" => Some(7),
        "volcano" => Some(8),
        "desert" => Some(9),
        "maple" => Some(10),
        "lunar" => Some(11),
        _ => None,
    }
}

/// A press or key-light pulse: colour (light, dark), intensity and length in ms.
pub(crate) type Pulse = (Option<(u32, u32)>, f32, f32);

/// Whitespace tokens of one line's value part; `"..."` is one token.
#[derive(Clone)]
pub(crate) struct Words<'a> {
    rest: &'a str,
}

impl<'a> Words<'a> {
    pub(in crate::builder) fn new(rest: &'a str) -> Self {
        Self { rest }
    }

    fn split(&self) -> Option<(&'a str, &'a str)> {
        let s = self.rest.trim_start();
        if s.is_empty() {
            return None;
        }
        let end = if let Some(body) = s.strip_prefix('"') {
            body.find('"').map_or(s.len(), |q| q + 2)
        } else {
            s.find(char::is_whitespace).unwrap_or(s.len())
        };
        Some((&s[..end], &s[end..]))
    }

    pub(in crate::builder) fn peek(&self) -> Option<&'a str> {
        self.split().map(|(t, _)| t)
    }

    pub(in crate::builder) fn next(&mut self) -> Option<&'a str> {
        let (t, rest) = self.split()?;
        self.rest = rest;
        Some(t)
    }

    pub(in crate::builder) fn value(&mut self, after: &'static str) -> Result<&'a str, LineProblem> {
        self.next().ok_or(LineProblem::MissingValue(after))
    }

    pub(crate) fn pick(&mut self, after: &'static str, allowed: &[&str]) -> Result<&'a str, LineProblem> {
        let v = self.value(after)?;
        if allowed.contains(&v) { Ok(v) } else { Err(LineProblem::UnknownValue(v.into())) }
    }

    pub(in crate::builder) fn hex(&mut self, after: &'static str) -> Result<u32, LineProblem> {
        let v = self.value(after)?;
        parse_hex(v).ok_or_else(|| LineProblem::UnknownValue(v.into()))
    }

    fn num(&mut self, after: &'static str) -> Result<f32, LineProblem> {
        let v = self.value(after)?;
        parse_num_unit(v).ok_or_else(|| LineProblem::UnknownValue(v.into()))
    }

    fn frac(&mut self, after: &'static str) -> Result<f32, LineProblem> {
        let v = self.value(after)?;
        parse_pct_or_frac(v).ok_or_else(|| LineProblem::UnknownValue(v.into()))
    }

    fn quoted(&mut self, after: &'static str) -> Result<String, LineProblem> {
        let v = self.value(after)?;
        v.strip_prefix('"')
            .and_then(|b| b.strip_suffix('"'))
            .map(str::to_string)
            .ok_or_else(|| LineProblem::UnknownValue(v.into()))
    }

    /// `-> #hex` when present.
    fn opt_arrow_hex(&mut self) -> Result<Option<u32>, LineProblem> {
        if self.peek() != Some("->") {
            return Ok(None);
        }
        self.next();
        self.hex("->").map(Some)
    }

    /// `/ #hex` (the dark variant) when present.
    /// `#L [/ #D]`: light and dark (the light one again when no dark is written).
    pub(in crate::builder) fn hex_pair(&mut self, after: &'static str) -> Result<(u32, u32), LineProblem> {
        let l = self.hex(after)?;
        Ok((l, self.opt_slash_hex()?.unwrap_or(l)))
    }

    /// The rest of a `press` / `keyLight` line: `[#L [/ #D]] [Ix | I%] [Nms | Ns]`, any order.
    fn pulse(&mut self, ms: f32) -> Result<Pulse, LineProblem> {
        let (mut colour, mut intensity, mut ms) = (None, 1.0, ms);
        while let Some(tok) = self.next() {
            if let Some(l) = parse_hex(tok).filter(|_| tok.starts_with('#')) {
                colour = Some((l, self.opt_slash_hex()?.unwrap_or(l)));
            } else if let Some(v) = tok.strip_suffix("ms") {
                ms = v.parse().map_err(|_| LineProblem::UnknownValue(tok.into()))?;
            } else if let Some(v) = tok.strip_suffix('s') {
                ms = v.parse::<f32>().map_err(|_| LineProblem::UnknownValue(tok.into()))? * 1000.0;
            } else {
                intensity = parse_strength(tok).ok_or_else(|| LineProblem::UnknownValue(tok.into()))?;
            }
        }
        Ok((colour, intensity, ms))
    }

    pub(crate) fn opt_slash_hex(&mut self) -> Result<Option<u32>, LineProblem> {
        if self.peek() != Some("/") {
            return Ok(None);
        }
        self.next();
        self.hex("/").map(Some)
    }

    pub(crate) fn finish(&mut self) -> Result<(), LineProblem> {
        match self.next() {
            None => Ok(()),
            Some(extra) => Err(LineProblem::UnknownValue(extra.into())),
        }
    }
}

/// Applies one drawn line's words; spec words the draw list cannot show yet go to the last argument.
pub(crate) type Applier = fn(&mut ThemeModel, &mut Words<'_>, &str, &mut Vec<&'static str>) -> Result<(), LineProblem>;

impl ThemeModel {
    pub(crate) fn from_expanded(
        expanded: &Expanded,
        shaders: Vec<Emitted>,
        backdrop_mdl: Option<Vec<u8>>,
        overlay_mdl: Option<Vec<u8>>,
    ) -> Result<Self, BuildError> {
        let mut m = Self { backdrop_mdl, overlay_mdl, ..Self::default() };
        let mut wrote_dark = false;
        let mut env_lines: Vec<(String, feel::EnvLine)> = Vec::new();
        for block in &expanded.blocks {
            let name = block.name.canonical();
            if block.name == BlockName::Env {
                for line in &block.lines {
                    let fail = |problem| BuildError::ThemeLine { block: name, line: line.clone(), problem };
                    let key = theme_keys::line_key(line);
                    theme_keys::lookup(block.name, key).ok_or_else(|| fail(LineProblem::UnknownKey(key.into())))?;
                    env_lines.push((line.clone(), feel::env_line(line).map_err(fail)?));
                }
                continue;
            }
            if let Some(kdl) = theme_keys::list_block(block.name) {
                if let (Kdl::Draw, BlockName::Motifs) = (kdl, block.name) {
                    for line in &block.lines {
                        m.apply_motif_line(line)
                            .map_err(|problem| BuildError::ThemeLine { block: name, line: line.clone(), problem })?;
                    }
                    continue;
                }
                if let (Kdl::Draw, BlockName::Layers) = (kdl, block.name) {
                    for line in &block.lines {
                        let mut later = Vec::new();
                        m.apply_layer_line(line, &mut later)
                            .map_err(|problem| BuildError::ThemeLine { block: name, line: line.clone(), problem })?;
                        m.undrawn.extend(later.into_iter().map(|why| Undrawn { block: name, line: line.clone(), why }));
                    }
                    continue;
                }
                if let (Kdl::Draw, BlockName::Rigs) = (kdl, block.name) {
                    for line in &block.lines {
                        let mut later = Vec::new();
                        m.apply_rig_line(line, &mut later)
                            .map_err(|problem| BuildError::ThemeLine { block: name, line: line.clone(), problem })?;
                        m.undrawn.extend(later.into_iter().map(|why| Undrawn { block: name, line: line.clone(), why }));
                    }
                    continue;
                }
                if let (Kdl::Later(why), false) = (kdl, block.lines.is_empty()) {
                    m.undrawn.push(Undrawn { block: name, line: name.to_string(), why });
                }
                continue;
            }
            let apply: Applier = match block.name {
                BlockName::Surface => Self::apply_surface_line,
                BlockName::Palette => {
                    wrote_dark = true;
                    |m, w, k, _| {
                        let mut again = w.clone();
                        m.light.apply_line(w, k)?;
                        m.dark.apply_line(&mut again, k)
                    }
                }
                BlockName::PaletteLight => |m, w, k, _| m.light.apply_line(w, k),
                BlockName::PaletteDark => {
                    wrote_dark = true;
                    |m, w, k, _| m.dark.apply_line(w, k)
                }
                BlockName::Keycap => Self::apply_keycap_line,
                BlockName::Effects => Self::apply_effects_line,
                BlockName::Type => Self::apply_type_line,
                BlockName::Feel => |m, w, k, _| match k {
                    "sound" => m.apply_sound(w),
                    "haptic" => m.apply_haptic(w),
                    _ => m.apply_cue(w),
                },
                BlockName::Hint => |m, w, k, _| m.apply_hint_line(w, k),
                // Every `layout` key is the host's (`theme_keys`); a drawn one would be a table bug.
                _ => |_, _, k, _| Err(LineProblem::UnknownKey(k.into())),
            };
            for line in &block.lines {
                let fail = |problem| BuildError::ThemeLine { block: name, line: line.clone(), problem };
                // The close of a `for <form> { … }` of the layout language (C4l); the rules are `LAYO`'s.
                if block.name == BlockName::Layout && line.trim() == "}" {
                    continue;
                }
                let key = theme_keys::line_key(line);
                match theme_keys::lookup(block.name, key) {
                    None => return Err(fail(LineProblem::UnknownKey(key.into()))),
                    Some(Kdl::Host(_)) => continue,
                    Some(Kdl::Later(why)) => {
                        m.undrawn.push(Undrawn { block: name, line: line.clone(), why });
                        continue;
                    }
                    Some(Kdl::Draw) => {}
                }
                if block.name == BlockName::Keycap && key == "artisan" {
                    m.apply_artisan_line(line.trim_start().strip_prefix("artisan").unwrap_or_default()).map_err(fail)?;
                    continue;
                }
                if block.name == BlockName::Keycap && key == "override" {
                    m.apply_override_line(line.trim_start().strip_prefix("override").unwrap_or_default()).map_err(fail)?;
                    continue;
                }
                let (_, rest) = line.split_once(':').ok_or_else(|| fail(LineProblem::NoKey))?;
                let mut words = Words::new(rest);
                let mut later = Vec::new();
                apply(&mut m, &mut words, key, &mut later).and_then(|()| words.finish()).map_err(fail)?;
                m.undrawn.extend(later.into_iter().map(|why| Undrawn { block: name, line: line.clone(), why }));
            }
        }
        if !wrote_dark {
            m.dark = m.light.clone();
        }
        m.check_feel().map_err(|problem| BuildError::ThemeLine { block: "feel", line: "cue".into(), problem })?;
        m.build_env_picks(env_lines).map_err(|(line, problem)| BuildError::ThemeLine { block: "env", line, problem })?;
        if matches!(m.key_light, 1 | 2) && (m.press_color.is_some() || m.press_intensity != 1.0 || m.press_ms != 260.0) {
            let why = "effects press: its colour, strength and length share the one telemetry ring, which keyLight takes";
            m.undrawn.push(Undrawn { block: "effects", line: "press".into(), why });
        }
        for s in shaders {
            let (point, live) = (s.point, s.live);
            let cs = CustomShader::from_emitted(s, &expanded.shaders);
            match point {
                ShaderPoint::Deck => (m.custom_deck_shader, m.deck_shader_live) = (Some(cs), live),
                ShaderPoint::Cap => m.custom_cap_shader = Some(cs),
                _ => {}
            }
        }
        Ok(m)
    }
}
