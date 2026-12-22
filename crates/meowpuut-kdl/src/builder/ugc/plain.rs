//! `theme.json` (the `@meow <=6.0` import output) read straight into a [`ThemeModel`], without the Mew front end.

use super::*;

impl ThemeModel {
    /// Compatibility adapter: `@meow <=6.0` `theme.json` -> `ThemeModel`.
    pub(crate) fn from_theme_json(v: &serde_json::Value) -> Option<Self> {
        let obj = v.as_object()?;
        let mut m = Self::default();
        if let Some(s) = obj.get("surface") {
            if let Some(mat) = s.get("material").and_then(|x| x.as_str()) { m.material = mat.into(); }
            if let Some(ms) = s.get("materialStrength").and_then(|x| x.as_f64()) { m.material_strength = ms as f32; }
            if let Some(gs) = s.get("glassShape").and_then(|x| x.as_str()) { m.glass_shape = gs.into(); }
            if let Some(gt) = s.get("glassStrength").and_then(|x| x.as_str()) { m.glass_strength = gt.into(); }
            if let Some(dc) = s.get("deckCorner").and_then(|x| x.as_str()) { m.deck_corner = dc.into(); }
            if let Some(dr) = s.get("deckRadius").and_then(|x| x.as_f64()) { m.deck_radius = dr as f32; }
            if let Some(sh) = s.get("shader").and_then(|x| x.get("kind")).and_then(|x| x.as_str()) {
                m.deck_shader_kind = match sh {
                    "liquidGlass" => 1, "waterRipple" => 2, "inkDiffusion" => 3, "filmRelief" => 4, "iridescentSilk" => 5, _ => 0,
                };
            }
        }
        if let Some(pal) = obj.get("palette") {
            if let Some(pl) = pal.get("light") { m.light.apply_json(pl); }
            if let Some(pd) = pal.get("dark") { m.dark.apply_json(pd); } else { m.dark = m.light.clone(); }
        }
        if let Some(kc) = obj.get("keycap") {
            if let Some(sh) = kc.get("shape").and_then(|x| x.as_str()) {
                if let Some(sk) = ShapeKind::from_name(sh) { m.key_shape = sk; }
            }
            if let Some(rm) = kc.get("rim").and_then(|x| x.as_str()) { m.key_rim = rm.into(); }
            if let Some(pr) = kc.get("profile").and_then(|x| x.as_str()) { m.key_profile = pr.into(); }
            if let Some(cr) = kc.get("cornerRadius").and_then(|x| x.as_f64()) { m.key_radius = Some(cr as f32); }
            if let Some(op) = kc.get("opacity").and_then(|x| x.as_f64()) { m.key_opacity = op as f32; }
            if let Some(sd) = kc.get("shadow").and_then(|x| x.as_f64()) { m.key_shadow = sd as f32; }
            if let Some(bw) = kc.get("borderWidth").and_then(|x| x.as_f64()) { m.key_border_w = bw as f32; }
            if let Some(sc) = kc.get("sculpt") {
                if let Some(d) = sc.get("depth").and_then(|x| x.as_f64()) { m.sculpt_depth = d as f32; }
                m.skirt_light = sc.get("skirtColor").and_then(|x| x.as_str()).and_then(parse_hex);
                m.skirt_dark = sc.get("darkSkirtColor").and_then(|x| x.as_str()).and_then(parse_hex).or(m.skirt_light);
            }
            if let Some(ovs) = kc.get("overrides").and_then(|x| x.as_object()) {
                let mut ordered: Vec<(&String, &serde_json::Value)> = ovs.iter().collect();
                ordered.sort_by_key(|(target, _)| (super::overrides::override_emit_rank(target), (*target).as_str()));
                for (target, entry) in ordered.into_iter().take(64) {
                    if !super::overrides::is_valid_target(target) { continue; }
                    let Some(em) = entry.as_object() else { continue };
                    let fill_top = em.get("fill").and_then(|x| x.as_str()).and_then(parse_hex);
                    let fill_bot = em.get("fill2").and_then(|x| x.as_str()).and_then(parse_hex);
                    let ov = KeyOverride {
                        target: target.clone(),
                        fill: fill_top.map(|c| (c, c)),
                        fill_to: fill_bot.map(|c| (c, c)),
                        text: em.get("text").and_then(|x| x.as_str()).and_then(parse_hex).map(|c| (c, c)),
                        border: em.get("border").and_then(|x| x.as_str()).and_then(parse_hex).map(|c| (c, c)),
                        glow: em.get("glow").and_then(|x| x.as_str()).and_then(parse_hex).map(|c| (c, c)),
                        radius: em.get("cornerRadius").and_then(|x| x.as_f64()).map(|r| (r as f32).clamp(0.0, 16.0)),
                    };
                    if ov.fill.is_some() || ov.text.is_some() || ov.border.is_some() || ov.glow.is_some() || ov.radius.is_some() {
                        m.key_overrides.push(ov);
                    }
                }
            }
        }
        if let Some(eff) = obj.get("effects") {
            if let Some(kin) = eff.get("kinematics") {
                if let Some(v) = kin.get("sinkDepth").and_then(|x| x.as_f64()) { m.sink_depth = v as f32; }
                if let Some(v) = kin.get("stiffness").and_then(|x| x.as_f64()) { m.stiffness = v as f32; }
                if let Some(v) = kin.get("damping").and_then(|x| x.as_f64()) { m.damping = v as f32; }
                if let Some(v) = kin.get("neighborRipple").and_then(|x| x.as_f64()) { m.ripple = v as f32; }
            }
        }
        // iOS `KeyboardKeyTheme.legendFont`: the theme's weight on every key; mono and pixel draw the
        // monospaced system face. Sizes scale by `keyScale` on character keys, else `utilityScale`.
        if let Some(ty) = obj.get("typography") {
            if let Some(f) = ty.get("fontFamily").and_then(|x| x.as_str()) {
                m.font_family = match f { "rounded" => 1, "serif" => 2, "mono" | "pixel" => 3, _ => 0 };
            }
            if let Some(w) = ty.get("fontWeight").and_then(|x| x.as_str()) {
                m.font_weight = match w { "light" => Some(0), "regular" => Some(1), "medium" => Some(2), "semibold" => Some(3), _ => None };
            }
            if let Some(v) = ty.get("keyScale").and_then(|x| x.as_f64()) { m.key_scale = v as f32; }
            if let Some(v) = ty.get("utilityScale").and_then(|x| x.as_f64()) { m.utility_scale = v as f32; }
            if let Some(v) = ty.get("candidateScale").and_then(|x| x.as_f64()) { m.candidate_scale = v as f32; }
        }
        if m.material == "pixel" {
            m.key_shape = ShapeKind::Stepped;
            m.font_family = 4;
        }
        Some(m)
    }
}

impl TonePalette {
    pub(crate) fn apply_json(&mut self, v: &serde_json::Value) {
        if let Some(arr) = v.get("deck").and_then(|x| x.as_array()) {
            if let Some(c0) = arr.first().and_then(|x| x.as_str()).and_then(parse_hex) {
                let c1 = arr.get(1).and_then(|x| x.as_str()).and_then(parse_hex).unwrap_or(c0);
                self.deck = vec![GradStop { color: c0, t: 0.0 }, GradStop { color: c1, t: 1.0 }];
            }
        }
        if let Some(a) = v.get("deckAngle").and_then(|x| x.as_f64()) { self.deck_angle_deg = a as f32; }
        if let Some(c) = v.get("barBg").and_then(|x| x.as_str()).and_then(parse_hex) { self.bar_bg = c; }
        if let Some(c) = v.get("ink").and_then(|x| x.as_str()).and_then(parse_hex) { self.ink = c; }
        if let Some(c) = v.get("inkSecondary").and_then(|x| x.as_str()).and_then(parse_hex) { self.ink_sec = c; }
        if let Some(arr) = v.get("pill").and_then(|x| x.as_array()) {
            if let Some(c0) = arr.first().and_then(|x| x.as_str()).and_then(parse_hex) {
                self.pill_top = c0;
                self.pill_bot = arr.get(1).and_then(|x| x.as_str()).and_then(parse_hex).unwrap_or(c0);
            }
        }
        if let Some(c) = v.get("pillText").and_then(|x| x.as_str()).and_then(parse_hex) { self.pill_text = c; }
        if let Some(c) = v.get("keyChar").and_then(|x| x.as_str()).and_then(parse_hex) {
            self.key_char = c;
            self.key_char_bot = c;
            self.key_pressed = None;
        }
        if let Some(c) = v.get("keyUtility").and_then(|x| x.as_str()).and_then(parse_hex) { self.key_util = c; self.key_util_bot = c; }
        if let Some(c) = v.get("keyText").and_then(|x| x.as_str()).and_then(parse_hex) { self.key_text = c; }
        if let Some(c) = v.get("keyBorder").and_then(|x| x.as_str()).and_then(parse_hex) { self.key_border = c; }
        if let Some(c) = v.get("accent").and_then(|x| x.as_str()).and_then(parse_hex) { self.accent = c; self.accent_bot = c; }
        self.wash = None;
    }
}
