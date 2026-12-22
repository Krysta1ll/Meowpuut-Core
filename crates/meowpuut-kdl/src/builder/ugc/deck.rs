//! `surface`, `cats` and the palettes: what the deck, the bar and the colours of the keys are made of.

use super::*;

impl ThemeModel {
    pub(crate) fn apply_surface_line(&mut self, w: &mut Words<'_>, key: &str, later: &mut Vec<&'static str>) -> Result<(), LineProblem> {
        match key {
            "material" => {
                let names = ["glass", "frosted", "matte", "enamel", "metal", "acrylic", "leather", "paper", "holographic", "pixel", "glyph"];
                self.material = w.pick("material", &names)?.to_string();
                if w.peek().is_some() {
                    let tok = w.value("material")?;
                    let ms = parse_strength(tok).ok_or_else(|| LineProblem::UnknownValue(tok.into()))?;
                    self.material_strength = ms.min(1.0);
                    self.material_ms = ms;
                }
            }
            "glass" => {
                self.glass_shape = w.pick("glass", &["capsule", "wave", "cloud", "flat"])?.to_string();
                if w.peek().is_some() {
                    self.glass_strength = w.pick("glass", &["soft", "balanced", "vivid"])?.to_string();
                }
            }
            "chevron" => {
                w.pick("chevron", &["line"])?;
                self.touch.chevron = Some(w.num("chevron")?.clamp(0.5, 6.0));
            }
            "plate" => self.touch.plate_fades = w.pick("plate", &["slide", "fade"])? == "fade",
            "circadian" => self.apply_circadian(w)?,
            "leftEnd" => self.left_end = self.apply_image_piece(w, "leftEnd", super::super::chassis_assets::max_end_pt())?,
            "rightEnd" => self.right_end = self.apply_image_piece(w, "rightEnd", super::super::chassis_assets::max_end_pt())?,
            "spaceMark" => self.space_mark = self.apply_image_piece(w, "spaceMark", super::super::chassis_assets::max_mark_pt())?,
            "motionBg" => self.apply_motion_bg(w, later)?,
            "barStyle" => {
                let style = w.pick("barStyle", &["capsule", "platen", "lcd", "scroll", "liquidIsland", "island"])?;
                self.bar_style = if style == "island" { "liquidIsland" } else { style }.to_string();
            }
            "barGlass" => {
                while let Some(word) = w.next() {
                    match word {
                        "opacity" => self.bar_opacity = Some(w.frac("opacity")?),
                        "border" => self.bar_border = Some(w.num("border")?.clamp(0.0, 3.0)),
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            "deckCorner" => self.deck_corner = w.pick("deckCorner", &["rounded", "square"])?.to_string(),
            "deckShaderLayer" => self.deck_shader_over_backdrop = w.pick("deckShaderLayer", &["underBackdrop", "overBackdrop"])? == "overBackdrop",
            "overlayLayer" => self.overlay_below_popup = w.pick("overlayLayer", &["abovePopup", "belowPopup"])? == "belowPopup",
            "deckRadius" => self.deck_radius = w.num("deckRadius")?.clamp(0.0, 40.0),
            "glyphScene" => {
                let name = w.value("glyphScene")?;
                self.glyph_scene = match name {
                    "auto" => None,
                    _ => Some(scene_name_index(name).ok_or_else(|| LineProblem::UnknownValue(name.into()))?),
                };
            }
            "depth" => self.glyph_deep = w.pick("depth", &["on", "off"])? == "on",
            "seam" => {
                w.pick("seam", &["top"])?;
                let top = w.num("top")?;
                w.pick("seam", &["bottom"])?;
                self.glyph_seam = (top.clamp(0.0, 40.0), w.num("bottom")?.clamp(0.0, 40.0));
            }
            "cats" => self.apply_cats(w)?,
            "shader" => {
                let name = w.pick("shader", &["none", "liquidGlass", "waterRipple", "inkDiffusion", "filmRelief", "iridescentSilk"])?;
                self.deck_shader_kind = match name {
                    "liquidGlass" => 1, "waterRipple" => 2, "inkDiffusion" => 3, "filmRelief" => 4, "iridescentSilk" => 5, _ => 0,
                };
                if w.peek().is_some_and(|t| parse_num_unit(t).is_some()) {
                    self.deck_shader_intensity = w.num("shader")?;
                }
                while let Some(word) = w.next() {
                    match word {
                        "speed" => self.deck_shader_speed = w.num("speed")?,
                        "scale" => self.deck_shader_scale = w.num("scale")?,
                        tint if tint.starts_with('#') => {
                            let l = parse_hex(tint).ok_or_else(|| LineProblem::UnknownValue(tint.into()))?;
                            self.shader_tint = Some((l, w.opt_slash_hex()?.unwrap_or(l)));
                        }
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            other => return Err(LineProblem::UnknownKey(other.into())),
        }
        Ok(())
    }

    /// `cats: <seating> [<art>] [style <art>] [scale …] [offset …]` (`surface` and `effects`). `scale` is `105%` or
    /// `1.05`, `offset` (`offsetX`) a signed fraction of the glass's width, `10%` or `0.1`; both are held to the
    /// Studio schema's ranges (`assets.cats.scale` 0.65..1.40, `offsetX` ±0.25) as the app hosts hold them.
    pub(crate) fn apply_cats(&mut self, w: &mut Words<'_>) -> Result<(), LineProblem> {
        const ARTS: [&str; 4] = ["sculpted", "classic", "pixel", "centenary"];
        self.cat_seating = w.pick("cats", &["perched", "edges", "hidden"])?.to_string();
        while let Some(word) = w.next() {
            match word {
                "style" => self.cat_art = w.pick("style", &ARTS)?.to_string(),
                art if ARTS.contains(&art) => self.cat_art = art.to_string(),
                "scale" => {
                    let tok = w.value("scale")?;
                    let s = parse_strength(tok).filter(|v| v.is_finite()).ok_or_else(|| LineProblem::UnknownValue(tok.into()))?;
                    self.cat_tweak.scale = s.clamp(*CatTweak::SCALE.start(), *CatTweak::SCALE.end());
                }
                "offset" | "offsetX" => {
                    let tok = w.value("offset")?;
                    let o = parse_signed_frac(tok).ok_or_else(|| LineProblem::UnknownValue(tok.into()))?;
                    self.cat_tweak.offset_x = o.clamp(*CatTweak::OFFSET_X.start(), *CatTweak::OFFSET_X.end());
                }
                other => return Err(LineProblem::UnknownValue(other.into())),
            }
        }
        Ok(())
    }
}

impl TonePalette {
    pub(crate) fn apply_line(&mut self, w: &mut Words<'_>, key: &str) -> Result<(), LineProblem> {
        match key {
            "deck" => {
                // `#a -> #b 30% -> #c`: unplaced stops share the span between placed ones.
                let first = w.hex("deck")?;
                let mut stops = vec![(first, Some(0.0))];
                while let Some(color) = w.opt_arrow_hex()? {
                    let at = if w.peek().is_some_and(|t| t.ends_with('%')) { Some(w.frac("->")?) } else { None };
                    stops.push((color, at));
                }
                if stops.len() == 1 {
                    stops.push((first, None));
                }
                if stops.len() > 8 {
                    return Err(LineProblem::UnknownValue(format!("{} deck stops (max 8)", stops.len())));
                }
                let last = stops.len() - 1;
                stops[last].1.get_or_insert(1.0);
                let mut placed = 0;
                for i in 1..=last {
                    if let Some(t) = stops[i].1 {
                        let t0 = stops[placed].1.expect("placed stop");
                        if t < t0 {
                            return Err(LineProblem::UnknownValue(format!("{}%", t * 100.0)));
                        }
                        for (j, stop) in stops.iter_mut().enumerate().take(i).skip(placed + 1) {
                            stop.1 = Some(t0 + (t - t0) * (j - placed) as f32 / (i - placed) as f32);
                        }
                        placed = i;
                    }
                }
                self.deck = stops.into_iter().map(|(color, t)| GradStop { color, t: t.expect("every stop placed") }).collect();
                if w.peek() == Some("@") {
                    w.next();
                    self.deck_angle_deg = w.num("@")?;
                }
            }
            "bar" => {
                self.bar_bg = w.hex("bar")?;
                while let Some(word) = w.next() {
                    match word {
                        "ink" => {
                            self.ink = w.hex("ink")?;
                            if let Some(sec) = w.opt_slash_hex()? {
                                self.ink_sec = sec;
                            }
                        }
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            "pill" => {
                self.pill_top = w.hex("pill")?;
                self.pill_bot = w.opt_arrow_hex()?.unwrap_or(self.pill_top);
                while let Some(word) = w.next() {
                    match word {
                        "text" => self.pill_text = w.hex("text")?,
                        "rim" => self.pill_rim = w.hex("rim")?,
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            "keys" => {
                self.key_char = w.hex("keys")?;
                self.key_char_bot = w.opt_arrow_hex()?.unwrap_or(self.key_char);
                self.key_pressed = None;
                while let Some(word) = w.next() {
                    match word {
                        "util" => {
                            self.key_util = w.hex("util")?;
                            self.key_util_bot = w.opt_arrow_hex()?.unwrap_or(self.key_util);
                        }
                        "accent" => {
                            self.accent = w.hex("accent")?;
                            self.accent_bot = w.opt_arrow_hex()?.unwrap_or(self.accent);
                        }
                        "space" => self.key_space = Some(w.hex("space")?),
                        "sheen" => self.key_sheen = Some(w.hex("sheen")?),
                        "balloon" => self.balloon = Some(w.hex("balloon")?),
                        "balloonEdge" => self.balloon_edge = Some(w.hex("balloonEdge")?),
                        "edge" => self.key_edge = Some(w.hex("edge")?),
                        "text" => self.key_text = w.hex("text")?,
                        "border" => self.key_border = w.hex("border")?,
                        "pressed" => self.key_pressed = Some(w.hex("pressed")?),
                        other => return Err(LineProblem::UnknownValue(other.into())),
                    }
                }
            }
            "accent" => {
                self.accent = w.hex("accent")?;
                self.accent_bot = w.opt_arrow_hex()?.unwrap_or(self.accent);
            }
            "wash" => self.wash = Some(w.hex("wash")?),
            other => return Err(LineProblem::UnknownKey(other.into())),
        }
        Ok(())
    }
}
