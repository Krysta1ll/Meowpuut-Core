//! `keycap`, `type` and `effects`: the keys' shape, legends and press.

use super::*;

impl ThemeModel {
    pub(crate) fn apply_type_line(&mut self, w: &mut Words<'_>, key: &str, _: &mut Vec<&'static str>) -> Result<(), LineProblem> {
        match key {
            "font" => {
                self.font_family = font_family(w.value("font")?)?;
                while let Some(word) = w.next() {
                    match word {
                        "scale" => self.apply_type_scale(w)?,
                        "auto" | "alwaysUpper" | "alwaysLower" => self.font_case = legend_case(word)?,
                        weight => self.font_weight = Some(font_weight(weight)?),
                    }
                }
            }
            "family" => self.font_family = font_family(w.value("family")?)?,
            "weight" => {
                self.font_weight = Some(font_weight(w.value("weight")?)?);
                if w.peek() == Some("/") {
                    w.next();
                    self.touch.accent_weight = Some(font_weight(w.value("weight")?)?);
                }
            }
            "case" => self.font_case = legend_case(w.value("case")?)?,
            "scale" => self.apply_type_scale(w)?,
            other => return Err(LineProblem::UnknownKey(other.into())),
        }
        Ok(())
    }

    /// `K% [/ U% [/ C%]]`: letter keys, other keys, candidates.
    pub(crate) fn apply_type_scale(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        let read = |w: &mut Words<'_>| {
            let tok = w.value("scale")?;
            parse_strength(tok).filter(|v| *v > 0.0).ok_or_else(|| LineProblem::UnknownValue(tok.into()))
        };
        self.key_scale = read(w)?;
        for slot in [&mut self.utility_scale, &mut self.candidate_scale] {
            if w.peek() != Some("/") {
                break;
            }
            w.next();
            *slot = read(w)?;
        }
        Ok(())
    }

    pub(crate) fn apply_keycap_line(&mut self, w: &mut Words<'_>, key: &str, later: &mut Vec<&'static str>) -> Result<(), LineProblem> {
        match key {
            "style" => {
                while let Some(word) = w.next() {
                    match word {
                        "shape" => {
                            let name = w.value("shape")?;
                            if name == "open" {
                                self.key_open = true;
                                self.key_shape = ShapeKind::Rect;
                            } else {
                                self.key_shape = ShapeKind::from_name(name).ok_or_else(|| LineProblem::UnknownValue(name.into()))?;
                            }
                        }
                        "rim" => {
                            let rims = ["none", "hairline", "foil", "glass", "chrome", "double", "glow", "stitched"];
                            self.key_rim = w.pick("rim", &rims)?.to_string();
                        }
                        // `enamel` is drawn by the sculpt bevel; the profile itself adds no ops yet.
                        "profile" => self.key_profile = w.pick("profile", &["flat", "enamel", "concave", "convex", "pillow"])?.to_string(),
                        "r" | "radius" => self.key_radius = Some(w.num("radius")?),
                        "opacity" => self.key_opacity = w.frac("opacity")?,
                        "shadow" => self.key_shadow = w.frac("shadow")?,
                        "blur" => self.key_shadow_blur = w.num("blur")?,
                        "sheen" => self.sheen_depth = w.frac("sheen")?,
                        "edge" => self.edge_w = w.num("edge")?,
                        "border" => self.key_border_w = w.num("border")?,
                        // C6 #5: what a v3 `KEY_FX` carries, and the shadow and legend the plain words cannot say.
                        "pressScale" => {
                            let x = w.frac("pressScale")?;
                            let y = if w.peek().is_some_and(|t| parse_pct_or_frac(t).is_some()) { w.frac("pressScale")? } else { x };
                            let fx = self.key_fx_mut();
                            (fx.scale_x, fx.scale_y) = (x.clamp(0.85, 1.15), y.clamp(0.85, 1.15));
                        }
                        "faceOnly" => self.key_fx_mut().flags |= 0x01,
                        "legendGlow" => self.key_fx_mut().flags |= 0x02,
                        "pressLegend" => {
                            let l = w.hex("pressLegend")?;
                            self.key_fx_mut().pressed_text = Some((l, w.opt_slash_hex()?.unwrap_or(l)));
                        }
                        "pressGlow" => {
                            let l = w.hex("pressGlow")?;
                            let pair = (l, w.opt_slash_hex()?.unwrap_or(l));
                            let radius = w.num("pressGlow")?.clamp(0.0, 24.0);
                            let fx = self.key_fx_mut();
                            (fx.glow, fx.glow_radius) = (Some(pair), radius);
                        }
                        "shadowDx" => self.key_shadow_dx = w.num("shadowDx")?,
                        "shadowDy" => self.key_shadow_dy = w.num("shadowDy")?,
                        "shadowColor" => {
                            let l = w.hex("shadowColor")?;
                            self.key_shadow_color = Some((l, w.opt_slash_hex()?.unwrap_or(l)));
                        }
                        "legendOnFace" => self.legend_on_face = true,
                        "press" => {
                            self.press_style = match w.pick("press", &["tint", "scale", "glow", "stepped", "open"])? {
                                "scale" => 1, "glow" => 2, "stepped" => 3, "open" => 4, _ => 0,
                            };
                            later.extend(crate::builder::emit::press_style_undrawn(self.press_style));
                        }
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            "sculpt" => {
                while let Some(word) = w.next() {
                    match word {
                        "depth" => self.sculpt_depth = w.num("depth")?,
                        "skirt" => {
                            let l = w.hex("skirt")?;
                            self.skirt_light = Some(l);
                            self.skirt_dark = Some(w.opt_slash_hex()?.unwrap_or(l));
                        }
                        "bevel" => {
                            let l = w.hex("bevel")?;
                            self.bevel_light = Some(l);
                            self.bevel_dark = Some(w.opt_slash_hex()?.unwrap_or(l));
                        }
                        "light" => self.light_angle = w.num("light")?,
                        "legend" => {
                            self.legend_style = match w.pick("legend", &["flat", "debossed", "embossed", "glowing"])? {
                                "debossed" => 1,
                                "embossed" => 2,
                                "glowing" => 3,
                                _ => 0,
                            };
                        }
                        "ornament" => {
                            self.ornament = match w.pick("ornament", &["none", "catEars", "cornerRivets", "scallop", "gemFacet"])? {
                                "catEars" => 1,
                                "cornerRivets" => 2,
                                "scallop" => 3,
                                "gemFacet" => 4,
                                _ => 0,
                            };
                        }
                        "subsurface" => self.subsurface = w.frac("subsurface")?,
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            "legend" => {
                if w.peek() != Some("bits") {
                    return self.touch.apply_legend(w);
                }
                w.next();
                self.legend_bit = w.num("bits")?.clamp(1.0, 6.0);
            }
            "space" => self.space_rule = w.pick("space", &["cap", "rule"])? == "rule",
            "return" => self.return_plate = w.pick("return", &["cap", "plate"])? == "plate",
            "spatial" => {
                // `gradient <mode> [#a, #b, …] [/ [#a, #b, …]] [N%]  zone <rule> #L [/ #D]  jitter <deg> [r <pt>]  hand <style>`
                // and what the legacy exporter (meowpuut-skin `ugc_dsl`) writes: the colour list is optional, `r <pt>` stands
                // alone, `radius` / `jitterRadius` and `handDrawn` are the same words.
                let mut sp = Spatial { strength: 0.65, ..Spatial::default() };
                let list = |w: &mut Words<'_>| -> Result<Vec<u32>, LineProblem> {
                    let mut out = Vec::new();
                    loop {
                        let tok = w.value("[")?;
                        let closes = tok.ends_with(']');
                        let bare = tok.trim_start_matches('[').trim_end_matches(']').trim_end_matches(',');
                        if !bare.is_empty() {
                            out.push(parse_hex(bare).ok_or_else(|| LineProblem::UnknownValue(tok.into()))?);
                        }
                        if closes {
                            return Ok(out);
                        }
                    }
                };
                while let Some(word) = w.next() {
                    match word {
                        "gradient" => {
                            sp.mode = match w.pick("gradient", &["none", "horizontal", "vertical", "radial", "diagonal"])? {
                                "horizontal" => 1, "vertical" => 2, "radial" => 3, "diagonal" => 4, _ => 0,
                            };
                            if w.peek().is_some_and(|t| t.starts_with('[')) {
                                sp.stops_light = list(w)?;
                                if w.peek() == Some("/") {
                                    w.next();
                                    sp.stops_dark = list(w)?;
                                }
                            }
                            if w.peek().is_some_and(|t| t.ends_with('%')) {
                                sp.strength = w.frac("gradient")?;
                            }
                        }
                        "zone" => {
                            sp.zone = match w.pick("zone", &["none", "checkerboard", "splitHands", "homeRow", "vowels", "columnStripe", "outerFrame"])? {
                                "checkerboard" => 1, "splitHands" => 2, "homeRow" => 3, "vowels" => 4, "columnStripe" => 5, "outerFrame" => 6, _ => 0,
                            };
                            if w.peek().is_some_and(|t| t.starts_with('#')) {
                                sp.zone_fill = Some(w.hex_pair("zone")?);
                            }
                        }
                        // Read once, at the boundary, into the range the renderer holds (0–1.8° and 0–3 pt, as MPThemeSpatial and
                        // the legacy schema): a number that is not finite, over the range, or in an unknown unit is the line's error.
                        "jitter" => sp.jitter_angle = jitter_angle(w.value("jitter")?)?,
                        "r" | "radius" | "jitterRadius" => sp.jitter_radius = jitter_radius(w.value("r")?)?,
                        "hand" | "handDrawn" => {
                            sp.hand = match w.pick("hand", &["none", "pencilDouble", "inkBleed", "stitchStamp"])? {
                                "pencilDouble" => 1, "inkBleed" => 2, "stitchStamp" => 3, _ => 0,
                            };
                        }
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
                self.spatial = Some(sp);
            }
            "hallmark" => {
                let mark = w.quoted("hallmark")?;
                if mark.is_empty() || mark.chars().count() > 4 {
                    return Err(LineProblem::UnknownValue(mark));
                }
                w.pick("hallmark", &["foil"])?;
                let l = w.hex("foil")?;
                let d = w.opt_slash_hex()?.unwrap_or(l);
                self.hallmark = Some((mark, l, d));
            }
            "touch" => self.touch.apply_feel(w)?,
            "popup" if w.peek() == Some("head") => {
                w.next();
                self.touch.apply_head(w)?;
            }
            "popup" => {
                while let Some(word) = w.next() {
                    let shape = if word == "shape" { w.value("shape")? } else { word };
                    match shape {
                        // iOS draws one balloon (`KeyBalloonGeometry`) whatever the theme names.
                        "teardrop" | "rounded" => {}
                        "pill" | "pixel" => later.push("popup pill/pixel: only the iOS balloon outline is in MDL1"),
                        "fill" => self.popup.fill = Some(w.hex_pair("fill")?),
                        "text" => self.popup.text = Some(w.hex_pair("text")?),
                        "border" => self.popup.border = Some(w.hex("border")?),
                        "scale" => {
                            let tok = w.value("scale")?;
                            if parse_strength(tok).ok_or_else(|| LineProblem::UnknownValue(tok.into()))? != 1.0 {
                                later.push("popup scale: the balloon is iOS-sized; MDL1 has no balloon scale yet");
                            }
                        }
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            other => return Err(LineProblem::UnknownKey(other.into())),
        }
        Ok(())
    }

    pub(crate) fn apply_effects_line(&mut self, w: &mut Words<'_>, key: &str, later: &mut Vec<&'static str>) -> Result<(), LineProblem> {
        match key {
            "kinematics" => {
                while let Some(word) = w.next() {
                    match word {
                        "sink" => self.sink_depth = w.num("sink")?,
                        "stiffness" => self.stiffness = w.num("stiffness")?,
                        "damping" => self.damping = w.num("damping")?,
                        "ripple" => self.ripple = w.frac("ripple")?,
                        "tilt" => self.tilt = w.num("tilt")?,
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            "pressEffect" | "press" => {
                const PRESS: [&str; 7] = ["none", "off", "ripple", "neonBurst", "confetti", "spotlight", "keyBounce"];
                self.press_effect = match w.pick("press", &PRESS)? {
                    "ripple" => 1, "neonBurst" => 2, "confetti" => 3, "spotlight" => 4, "keyBounce" => 5, _ => 0,
                };
                (self.press_color, self.press_intensity, self.press_ms) = w.pulse(self.press_ms)?;
            }
            "keyLight" => {
                self.key_light = match w.pick("keyLight", &["none", "off", "waveCross", "radialWave", "heatmap", "barStrike"])? {
                    "waveCross" => 1,
                    "radialWave" => 2,
                    "heatmap" => 3,
                    // The deck's `repeatBars` rods lift by their distance from the newest key (`chassis`); no telemetry ring.
                    "barStrike" => 4,
                    _ => 0,
                };
                (self.key_light_color, self.key_light_intensity, self.key_light_ms) = w.pulse(self.key_light_ms)?;
            }
            "triggers" => {
                while let Some(word) = w.next() {
                    match word {
                        "return" => {
                            self.return_trig = match w.pick("return", &["none", "carriageSweep", "burst", "flash"])? {
                                "carriageSweep" => 1,
                                "burst" => 2,
                                "flash" => 3,
                                _ => 0,
                            };
                        }
                        "space" => {
                            self.space_trig = match w.pick("space", &["none", "wideRipple", "energyBar"])? {
                                "wideRipple" => 1,
                                "energyBar" => 2,
                                _ => 0,
                            };
                        }
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            "particles" => {
                self.particle_kind = match w.pick("particles", &["none", "off", "petal", "sparkle", "snow", "heart", "star"])? {
                    "petal" => 1, "sparkle" => 2, "snow" => 3, "heart" => 4, "star" => 5, _ => 0,
                };
                let mut colours = false;
                while let Some(word) = w.next() {
                    match word {
                        "density" => self.particle_density = w.num("density")?.clamp(0.0, 2.0),
                        d if d.ends_with('x') => {
                            self.particle_density = parse_num_unit(d).ok_or_else(|| LineProblem::UnknownValue(d.into()))?.clamp(0.0, 2.0);
                        }
                        c if c.trim_matches(|ch| ch == '[' || ch == ']' || ch == ',').is_empty() || c == "/" => {}
                        c => {
                            parse_hex(c.trim_matches(|ch| ch == '[' || ch == ']' || ch == ',')).ok_or_else(|| LineProblem::UnknownValue(c.into()))?;
                            colours = true;
                        }
                    }
                }
                if colours {
                    later.push("particle colours: ANIM_KEY particles carry kind and density, not a colour list");
                }
            }
            "cats" => self.apply_cats(w)?,
            "scene" => self.apply_scene(w, later)?,
            "popups" => {
                self.popups = matches!(w.pick("popups", &["on", "off", "true", "false"])?, "on" | "true");
            }
            other => return Err(LineProblem::UnknownKey(other.into())),
        }
        Ok(())
    }
}

/// `jitter`'s angle in degrees: `0.5`, `0.5deg` or `0.0087rad`, finite and within 0–1.8°.
fn jitter_angle(tok: &str) -> Result<f32, LineProblem> {
    let bad = || LineProblem::UnknownValue(tok.into());
    let (digits, per_unit) = match (tok.strip_suffix("rad"), tok.strip_suffix("deg")) {
        (Some(d), _) => (d, 180.0 / std::f32::consts::PI),
        (_, Some(d)) => (d, 1.0),
        _ => (tok, 1.0),
    };
    let v = digits.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(bad)? * per_unit;
    if (0.0..=1.8).contains(&v) { Ok(v) } else { Err(bad()) }
}

/// `r`'s radius in points: `0.75` or `0.75pt`, finite and within 0–3 pt.
fn jitter_radius(tok: &str) -> Result<f32, LineProblem> {
    let bad = || LineProblem::UnknownValue(tok.into());
    let v = tok.strip_suffix("pt").unwrap_or(tok).parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(bad)?;
    if (0.0..=3.0).contains(&v) { Ok(v) } else { Err(bad()) }
}
