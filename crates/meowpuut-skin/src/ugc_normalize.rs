//! Lenient AI / `@meow` input normalizer that maps natural LLM synonyms, clamps out-of-range
//! aesthetic numbers, fills omitted defaults, and rescues unreadable contrast BEFORE running
//! the strict security & canonical validator (`ugc_schema::validate_and_rewrite`).

use serde_json::{json, Map, Value};

use crate::manifest::{contrast, parse_color};
use crate::ugc_safety::check_quick_mark;
use crate::ugc_schema::{
    default_theme_json, derive_contrast_pill, is_override_target, BOTTOM_SLOTS, MAX_ARTISAN_CAPS,
    MAX_KEY_OVERRIDES, MAX_MOTIFS, MAX_RIG_NODES, MAX_SHAPE_PRIMITIVES, MAX_VECTOR_LAYERS,
    MAX_VECTOR_OPACITY, THEME_SCHEMA,
};

fn key_slug(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

pub fn normalize_hex_str(raw: &str) -> Option<String> {
    let s = raw.trim().trim_end_matches([',', ';']);
    let hex = s.strip_prefix('#')?;
    match hex.len() {
        3 if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            let b = hex.as_bytes();
            let full = [b[0], b[0], b[1], b[1], b[2], b[2]];
            Some(format!("#{}", std::str::from_utf8(&full).ok()?.to_ascii_uppercase()))
        }
        6 | 8 if hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
            Some(format!("#{}", hex[..6].to_ascii_uppercase()))
        }
        _ => None,
    }
}

fn norm_hex_field(m: &mut Map<String, Value>, key: &str, fallback: &str) {
    let fixed = m
        .get(key)
        .and_then(Value::as_str)
        .and_then(normalize_hex_str)
        .unwrap_or_else(|| fallback.to_string());
    m.insert(key.into(), json!(fixed));
}

fn norm_opt_hex(m: &mut Map<String, Value>, key: &str) {
    if let Some(val) = m.get(key).cloned() {
        if let Some(h) = val.as_str().and_then(normalize_hex_str) {
            m.insert(key.into(), json!(h));
        } else {
            m.remove(key);
        }
    }
}

fn clamp_f64(m: &mut Map<String, Value>, key: &str, lo: f64, hi: f64, default: Option<f64>) {
    let parsed = m.get(key).and_then(|v| {
        v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches(['%', 'x', 'p', 't']).parse::<f64>().ok()))
    });
    match (parsed.filter(|x| x.is_finite()), default) {
        (Some(x), _) => {
            let c = ((x.clamp(lo, hi)) * 1000.0).round_ties_even() / 1000.0;
            m.insert(key.into(), json!(c));
        }
        (None, Some(d)) => {
            m.insert(key.into(), json!(d));
        }
        (None, None) => {
            m.remove(key);
        }
    }
}

fn clamp_i64(m: &mut Map<String, Value>, key: &str, lo: i64, hi: i64, default: Option<i64>) {
    let parsed = m.get(key).and_then(|v| {
        v.as_i64().or_else(|| v.as_f64().filter(|x| x.is_finite()).map(|x| x.round() as i64))
    });
    match (parsed, default) {
        (Some(x), _) => {
            m.insert(key.into(), json!(x.clamp(lo, hi)));
        }
        (None, Some(d)) => {
            m.insert(key.into(), json!(d));
        }
        (None, None) => {
            m.remove(key);
        }
    }
}

fn map_enum(m: &mut Map<String, Value>, key: &str, map_fn: fn(&str) -> &'static str) {
    let cur = m.get(key).and_then(Value::as_str).unwrap_or("");
    m.insert(key.into(), json!(map_fn(&key_slug(cur))));
}

fn map_opt_enum(m: &mut Map<String, Value>, key: &str, map_fn: fn(&str) -> &'static str) {
    if let Some(s) = m.get(key).and_then(Value::as_str) {
        m.insert(key.into(), json!(map_fn(&key_slug(s))));
    }
}

pub fn norm_font_family(s: &str) -> &'static str {
    match s {
        "rounded" | "round" | "soft" | "maru" => "rounded",
        "serif" | "song" | "mincho" | "editorial" | "roman" | "georgia" | "times" => "serif",
        "mono" | "monospace" | "code" | "fixed" | "typewriter" | "console" | "courier" => "mono",
        "pixel" | "bitmap" | "dot" | "arcade" | "retro" | "8bit" | "dotmatrix" => "pixel",
        _ => "system",
    }
}

pub fn norm_font_weight(s: &str) -> &'static str {
    match s {
        "light" | "thin" | "ultralight" | "extralight" | "200" | "300" => "light",
        "medium" | "500" => "medium",
        "semibold" | "demibold" | "bold" | "heavy" | "black" | "600" | "700" | "800" | "900" => "semibold",
        _ => "regular",
    }
}

pub fn norm_case_mode(s: &str) -> &'static str {
    match s {
        "alwaysupper" | "upper" | "uppercase" | "allcaps" | "caps" | "capital" => "alwaysUpper",
        "alwayslower" | "lower" | "lowercase" | "small" => "alwaysLower",
        _ => "auto",
    }
}

fn norm_material(s: &str) -> &'static str {
    match s {
        "frosted" | "frost" | "frostedglass" | "blur" | "translucent" => "frosted",
        "matte" | "flat" | "velvet" | "wood" | "fabric" | "cloth" | "stone" | "rubber" | "silicone" => "matte",
        "enamel" | "porcelain" | "ceramic" | "lacquer" | "urushi" | "glaze" | "jade" => "enamel",
        "pixel" | "8bit" | "retro" | "arcade" => "pixel",
        "metal" | "brushed" | "brushedmetal" | "aluminum" | "aluminium" | "titanium" | "steel" | "brass" | "copper" | "gold" | "silver" | "chrome" | "anodized" => "metal",
        "acrylic" | "plastic" | "pbt" | "abs" | "polycarbonate" | "resin" => "acrylic",
        "leather" | "suede" | "calfskin" | "hide" => "leather",
        "paper" | "washi" | "parchment" | "linen" | "cotton" | "ink" => "paper",
        "holographic" | "holo" | "iridescent" | "prism" | "aurora" | "pearl" | "neon" => "holographic",
        _ => "glass",
    }
}

fn blend_rgb(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    let mix = |x: u8, y: u8| ((f64::from(x) * (1.0 - t) + f64::from(y) * t).round().clamp(0.0, 255.0)) as u8;
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}

fn rescue_fg_contrast(fg_hex: &str, bgs: &[[u8; 3]], min_ratio: f64) -> String {
    let Some(fg) = parse_color(fg_hex) else { return "#FFFFFF".into() };
    let worst = |c: [u8; 3]| bgs.iter().map(|bg| contrast(c, *bg)).fold(f64::INFINITY, f64::min);
    if worst(fg) >= min_ratio {
        return format!("#{:02X}{:02X}{:02X}", fg[0], fg[1], fg[2]);
    }
    let white = [250, 250, 252];
    let black = [18, 18, 22];
    let target = if worst(white) >= worst(black) { white } else { black };
    for step in 1..=20 {
        let candidate = blend_rgb(fg, target, f64::from(step) / 20.0);
        if worst(candidate) >= min_ratio {
            return format!("#{:02X}{:02X}{:02X}", candidate[0], candidate[1], candidate[2]);
        }
    }
    format!("#{:02X}{:02X}{:02X}", target[0], target[1], target[2])
}

/// Refuses a signed-skin manifest (`manifest.json`, top-level `"schema": 1`, see
/// [`crate::manifest`]) before lenient normalization. Such a draft only becomes a skin through
/// its signed package; normalizing it would install an unrelated schema 2 theme.
pub fn reject_signed_skin_manifest(root: &Value) -> crate::Result<()> {
    if root.get("schema").and_then(Value::as_u64) == Some(1) {
        return Err(crate::Error::new(
            crate::Code::Kind,
            "this is a signed skin manifest (schema 1), not a theme; install its packaged .mpskin file instead",
        ));
    }
    Ok(())
}

/// Normalizes an AI- or `@meow`-produced `Value` in place so harmless LLM naming aliases,
/// out-of-bounds numbers, omitted optional fields, or low-contrast colors never fail import.
pub fn normalize_lenient_theme(root: &mut Value) {
    let Ok(def_str) = default_theme_json("ai_theme", "AI 自訂主題") else { return };
    let Ok(def_val) = serde_json::from_str::<Value>(&def_str) else { return };
    let Some(rm) = root.as_object_mut() else { return };

    for sec in ["meta", "surface", "palette", "keycap", "layout", "typography", "effects"] {
        if !rm.get(sec).is_some_and(Value::is_object) {
            rm.insert(sec.into(), def_val[sec].clone());
        }
    }
    rm.retain(|k, _| matches!(k.as_str(), "meta" | "surface" | "palette" | "keycap" | "layout" | "typography" | "effects" | "assets"));

    if let Some(meta) = rm.get_mut("meta").and_then(Value::as_object_mut) {
        meta.retain(|k, _| matches!(k.as_str(), "schema" | "id" | "name" | "base" | "author"));
        meta.insert("schema".into(), json!(THEME_SCHEMA));
        if !meta.get("id").and_then(Value::as_str).is_some_and(crate::names::is_name) {
            meta.insert("id".into(), json!("ai_custom_theme"));
        }
        if let Some(n) = meta.get("name").and_then(Value::as_str) {
            let trimmed: String = n.trim().chars().take(24).collect();
            meta.insert("name".into(), json!(if trimmed.is_empty() { "AI 自訂主題".into() } else { trimmed }));
        } else {
            meta.insert("name".into(), json!("AI 自訂主題"));
        }
        map_enum(meta, "base", |s| match s { "classic" => "classic", "pixel" | "8bit" | "retro" => "pixel", _ => "current" });
    }

    if let Some(surf) = rm.get_mut("surface").and_then(Value::as_object_mut) {
        surf.retain(|k, _| matches!(
            k.as_str(),
            "material" | "glassShape" | "glassStrength" | "background" | "layers" | "materialStrength"
            | "barStyle" | "deckCorner" | "deckRadius" | "barOpacity" | "barBorderWidth"
            | "shader" | "deckShader" | "circadian" | "motifs"
        ));
        map_enum(surf, "material", norm_material);
        map_enum(surf, "glassShape", |s| match s { "wave" => "wave", "cloud" => "cloud", _ => "capsule" });
        map_enum(surf, "glassStrength", |s| match s { "soft" | "subtle" | "low" | "light" => "soft", "vivid" | "strong" | "high" | "clear" => "vivid", _ => "balanced" });
        if surf.contains_key("materialStrength") { clamp_f64(surf, "materialStrength", 0.0, 1.5, None); }
        map_opt_enum(surf, "deckCorner", |s| match s { "square" | "sharp" | "flat" | "rect" | "fullbleed" => "square", _ => "rounded" });
        if surf.contains_key("deckRadius") { clamp_f64(surf, "deckRadius", 0.0, 36.0, None); }
        if surf.contains_key("barOpacity") { clamp_f64(surf, "barOpacity", 0.15, 1.0, None); }
        if surf.contains_key("barBorderWidth") { clamp_f64(surf, "barBorderWidth", 0.0, 3.0, None); }
        map_opt_enum(surf, "barStyle", |s| match s {
            "platen" | "roller" | "typewriter" => "platen",
            "lcd" | "oled" | "screen" | "digital" | "dotmatrix" | "vfd" => "lcd",
            "scroll" | "makimono" | "parchment" => "scroll",
            "liquidisland" | "island" | "dynamicisland" | "floating" => "liquidIsland",
            _ => "capsule",
        });
        if let Some(sh) = surf.get_mut("shader").and_then(Value::as_object_mut) {
            sh.retain(|k, _| matches!(k.as_str(), "kind" | "intensity" | "speed" | "scale" | "tint" | "darkTint"));
            map_enum(sh, "kind", |s| match s {
                "liquidglass" | "glass" | "refraction" | "caustics" => "liquidGlass",
                "waterripple" | "water" | "ripple" | "pond" => "waterRipple",
                "inkdiffusion" | "ink" | "sumi" | "watercolor" => "inkDiffusion",
                "filmrelief" | "film" | "grain" | "relief" | "noise" | "brushed" => "filmRelief",
                "iridescentsilk" | "silk" | "iridescent" | "pearl" | "holo" => "iridescentSilk",
                _ => "none",
            });
            clamp_f64(sh, "intensity", 0.0, 1.5, Some(1.0));
            clamp_f64(sh, "speed", 0.1, 2.5, Some(1.0));
            clamp_f64(sh, "scale", 0.4, 2.5, Some(1.0));
            norm_opt_hex(sh, "tint");
            norm_opt_hex(sh, "darkTint");
        }
        normalize_opt_shareable_shader(surf, "deckShader");
        normalize_circadian(surf);
        if let Some(marr) = surf.get_mut("motifs").and_then(Value::as_array_mut) {
            normalize_motifs(marr);
        }
        if let Some(arr) = surf.get_mut("layers").and_then(Value::as_array_mut) {
            normalize_layers(arr);
        }
    }

    normalize_palettes(rm, &def_val["palette"]);
    normalize_keycap_layout_typo_effects(rm, &def_val);

    // Resolve effective deck shader precedence (B-05): local `assets.customShader`
    // overrides shareable `surface.deckShader` when both are present.
    let has_custom_shader = rm
        .get("assets")
        .and_then(|a| a.get("customShader"))
        .and_then(Value::as_object)
        .and_then(|c| c.get("code"))
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    if has_custom_shader {
        if let Some(surf) = rm.get_mut("surface").and_then(Value::as_object_mut) {
            surf.remove("deckShader");
        }
    }
}

fn normalize_palettes(rm: &mut Map<String, Value>, def_pal: &Value) {
    let has_bg = rm.get("surface").and_then(|s| s.get("background")).is_some_and(|v| !v.is_null());
    let Some(pal) = rm.get_mut("palette").and_then(Value::as_object_mut) else { return };
    if !pal.get("light").is_some_and(Value::is_object) {
        let fb = pal.get("dark").filter(|v| v.is_object()).cloned().unwrap_or_else(|| def_pal["light"].clone());
        pal.insert("light".into(), fb);
    }
    if !pal.get("dark").is_some_and(Value::is_object) {
        let fb = pal.get("light").filter(|v| v.is_object()).cloned().unwrap_or_else(|| def_pal["dark"].clone());
        pal.insert("dark".into(), fb);
    }
    pal.retain(|k, _| k == "light" || k == "dark");

    for mode in ["light", "dark"] {
        let dp = &def_pal[mode];
        let Some(pm) = pal.get_mut(mode).and_then(Value::as_object_mut) else { continue };
        pm.retain(|k, _| matches!(k.as_str(), "deck" | "deckAngle" | "barBg" | "ink" | "inkSecondary" | "pill" | "pillText" | "accent" | "contrastPill" | "keyChar" | "keyUtility" | "keyText" | "keyBorder"));
        let mut deck: Vec<String> = pm.get("deck").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).filter_map(normalize_hex_str).take(3).collect())
            .unwrap_or_default();
        if deck.is_empty() {
            deck = dp["deck"].as_array().unwrap().iter().filter_map(Value::as_str).map(String::from).collect();
        }
        pm.insert("deck".into(), json!(deck));
        clamp_f64(pm, "deckAngle", 0.0, 360.0, Some(180.0));

        for k in ["barBg", "ink", "inkSecondary", "pillText", "accent", "keyChar", "keyUtility", "keyText", "keyBorder"] {
            norm_hex_field(pm, k, dp[k].as_str().unwrap_or("#888888"));
        }
        let mut pill: Vec<String> = pm.get("pill").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).filter_map(normalize_hex_str).take(2).collect())
            .unwrap_or_default();
        if pill.is_empty() {
            let acc = pm["accent"].as_str().unwrap_or("#B83B5E").to_string();
            pill = vec![acc.clone(), acc];
        } else if pill.len() == 1 {
            pill.push(pill[0].clone());
        }
        pm.insert("pill".into(), json!(pill.clone()));

        if !has_bg {
            if let Some(bg) = parse_color(pm["barBg"].as_str().unwrap_or("")) {
                let fixed_ink = rescue_fg_contrast(pm["ink"].as_str().unwrap_or("#000000"), &[bg], 2.6);
                pm.insert("ink".into(), json!(fixed_ink));
            }
            if let Some(p0) = parse_color(&pill[0]) {
                let fixed_pt = rescue_fg_contrast(pm["pillText"].as_str().unwrap_or("#FFFFFF"), &[p0], 2.6);
                pm.insert("pillText".into(), json!(fixed_pt));
            }
            // The return key draws the same pillText on the accent. A light accent beside a dark pill leaves no
            // text colour that reads on both, so the accent moves instead.
            if let Some(pt) = parse_color(pm["pillText"].as_str().unwrap_or("")) {
                let fixed_acc = rescue_fg_contrast(pm["accent"].as_str().unwrap_or("#B83B5E"), &[pt], 2.6);
                pm.insert("accent".into(), json!(fixed_acc));
            }
            if let (Some(kc), Some(ku)) = (
                parse_color(pm["keyChar"].as_str().unwrap_or("")),
                parse_color(pm["keyUtility"].as_str().unwrap_or("")),
            ) {
                let fixed_kt = rescue_fg_contrast(pm["keyText"].as_str().unwrap_or("#000000"), &[kc, ku], 2.6);
                pm.insert("keyText".into(), json!(fixed_kt));
            }
        }
        if let (Some(p1), Some(acc)) = (
            parse_color(&pill[1]),
            parse_color(pm["accent"].as_str().unwrap_or("")),
        ) {
            pm.insert("contrastPill".into(), json!(derive_contrast_pill(p1, acc)));
        }
    }
}

fn normalize_keycap_layout_typo_effects(rm: &mut Map<String, Value>, def_val: &Value) {
    if let Some(kc) = rm.get_mut("keycap").and_then(Value::as_object_mut) {
        kc.retain(|k, _| matches!(k.as_str(), "cornerRadius" | "opacity" | "shadow" | "borderWidth" | "pressStyle" | "shape" | "rim" | "profile" | "sculpt" | "spatial" | "artisan" | "capShader" | "popup" | "overrides"));
        clamp_f64(kc, "cornerRadius", 0.0, 16.0, Some(8.0));
        clamp_f64(kc, "opacity", 0.25, 1.0, Some(0.94));
        clamp_f64(kc, "shadow", 0.0, 1.0, Some(0.35));
        clamp_f64(kc, "borderWidth", 0.0, 2.0, Some(0.5));
        map_enum(kc, "pressStyle", |s| match s { "scale" | "bounce" | "shrink" | "spring" => "scale", "glow" | "flash" | "bloom" | "neon" => "glow", "stepped" | "mechanical" | "snap" | "sink" | "click" => "stepped", _ => "tint" });
        map_opt_enum(kc, "shape", |s| match s { "pill" | "capsule" | "oval" => "pill", "squircle" | "superellipse" | "ios" => "squircle", "bevel" | "angled" | "vintage" => "bevel", "flat" | "square" | "sharp" => "flat", "circle" | "round" | "typewriter" => "circle", "chamfer" | "octagon" | "cut" | "mech" => "chamfer", _ => "rounded" });
        map_opt_enum(kc, "rim", |s| match s { "chrome" | "metal" | "silver" | "gold" | "brass" | "ring" => "chrome", "double" | "twin" | "inline" => "double", "glow" | "neon" | "halo" | "lit" => "glow", "stitched" | "stitch" | "seam" | "dashed" => "stitched", _ => "none" });
        map_opt_enum(kc, "profile", |s| match s { "concave" | "dished" | "spherical" | "sa" | "cherry" | "oem" | "sculpted" => "concave", "convex" | "domed" | "space" => "convex", "pillow" | "soft" | "puff" | "cushion" => "pillow", _ => "flat" });
        if let Some(sc) = kc.get_mut("sculpt").and_then(Value::as_object_mut) {
            sc.retain(|k, _| matches!(k.as_str(), "depth" | "skirtColor" | "darkSkirtColor" | "lightAngle" | "legendStyle" | "ornament" | "subsurface"));
            if sc.contains_key("depth") { clamp_f64(sc, "depth", 0.0, 8.0, None); }
            norm_opt_hex(sc, "skirtColor");
            norm_opt_hex(sc, "darkSkirtColor");
            if sc.contains_key("lightAngle") { clamp_f64(sc, "lightAngle", 0.0, 360.0, None); }
            map_opt_enum(sc, "legendStyle", |s| match s { "debossed" | "engraved" | "incised" | "etched" | "sunken" | "carved" => "debossed", "embossed" | "raised" | "relief" => "embossed", "glowing" | "backlit" | "neon" | "shine" | "lit" => "glowing", _ => "flat" });
            map_opt_enum(sc, "ornament", |s| match s { "catears" | "ears" | "cat" | "neko" => "catEars", "cornerrivets" | "rivets" | "screws" | "bolts" | "studs" => "cornerRivets", "scallop" | "lace" | "petal" | "floral" => "scallop", "gemfacet" | "gem" | "facet" | "crystal" | "diamond" | "jewel" => "gemFacet", _ => "none" });
            if sc.contains_key("subsurface") { clamp_f64(sc, "subsurface", 0.0, 1.0, None); }
        }
        normalize_key_spatial(kc);
        normalize_artisan(kc);
        normalize_opt_shareable_shader(kc, "capShader");
        normalize_popup(kc);
        if let Some(ov) = kc.get_mut("overrides").and_then(Value::as_object_mut) {
            let valid_keys: Vec<String> = ov.keys()
                .filter(|k| is_override_target(k.as_str()))
                .take(MAX_KEY_OVERRIDES)
                .cloned()
                .collect();
            ov.retain(|k, _| valid_keys.contains(k));
            let mut empty_keys = Vec::new();
            for (k, entry) in ov.iter_mut() {
                if let Some(em) = entry.as_object_mut() {
                    em.retain(|f, _| matches!(f.as_str(), "fill" | "fill2" | "text" | "border" | "cornerRadius" | "glow" | "label"));
                    for cf in ["fill", "fill2", "text", "border", "glow"] { norm_opt_hex(em, cf); }
                    if em.contains_key("cornerRadius") { clamp_f64(em, "cornerRadius", 0.0, 16.0, None); }
                    if em.is_empty() { empty_keys.push(k.clone()); }
                } else {
                    empty_keys.push(k.clone());
                }
            }
            for k in empty_keys { ov.remove(&k); }
        }
    }

    if let Some(lay) = rm.get_mut("layout").and_then(Value::as_object_mut) {
        lay.retain(|k, _| matches!(k.as_str(), "keyHeightDelta" | "keyGap" | "rowGap" | "sideMargin" | "bottomOffset" | "bottomRow" | "quickMarks" | "deckMode" | "stageRatio"));
        clamp_i64(lay, "keyHeightDelta", -8, 12, Some(0));
        clamp_f64(lay, "keyGap", 2.0, 10.0, Some(5.0));
        clamp_f64(lay, "rowGap", 4.0, 14.0, Some(10.0));
        clamp_f64(lay, "sideMargin", 0.0, 16.0, Some(4.0));
        clamp_f64(lay, "bottomOffset", 0.0, 36.0, Some(0.0));
        map_opt_enum(lay, "deckMode", |s| match s {
            "stageonekey" | "onekey" | "singlekey" | "onebutton" | "flappy" | "arcade1" => "stageOneKey",
            "stagetwokey" | "twokey" | "dualkey" | "twobutton" | "arcade2" | "paddles" => "stageTwoKey",
            "stagethreekey" | "threekey" | "arcade3" | "dpad" => "stageThreeKey",
            "pianodeck" | "piano" | "musicdeck" | "kalimbadeck" => "pianoDeck",
            "orthogrid" | "ortho" | "ortholinear" | "matrix" | "planck" => "orthoGrid",
            _ => "standard",
        });
        if lay.get("deckMode").and_then(Value::as_str) == Some("standard") {
            lay.remove("deckMode");
        }
        if lay.contains_key("stageRatio") {
            clamp_f64(lay, "stageRatio", 0.45, 0.78, None);
        }

        let raw_slots: Vec<&str> = lay.get("bottomRow").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let mut slots: Vec<&'static str> = Vec::new();
        for rs in raw_slots {
            let mapped = match key_slug(rs).as_str() {
                "symbols" | "sym" | "123" | "numbers" => Some("symbols"),
                "togglelang" | "globe" | "lang" | "switch" => Some("toggleLang"),
                "emoji" | "smiley" => Some("emoji"),
                "comma" => Some("comma"),
                "period" | "dot" => Some("period"),
                "space" | "spacebar" => Some("space"),
                "return" | "enter" => Some("return"),
                _ => BOTTOM_SLOTS.iter().copied().find(|b| b.eq_ignore_ascii_case(rs)),
            };
            if let Some(s) = mapped {
                if !slots.contains(&s) { slots.push(s); }
            }
        }
        if !slots.contains(&"symbols") { slots.insert(0, "symbols"); }
        if !slots.contains(&"toggleLang") {
            let pos = slots.iter().position(|s| *s == "symbols").map(|i| i + 1).unwrap_or(0);
            slots.insert(pos, "toggleLang");
        }
        if !slots.contains(&"space") {
            let pos = slots.iter().position(|s| *s == "return").unwrap_or(slots.len());
            slots.insert(pos, "space");
        }
        if !slots.contains(&"return") { slots.push("return"); }
        while slots.len() > 7 {
            if let Some(idx) = slots.iter().position(|s| !matches!(*s, "symbols" | "toggleLang" | "space" | "return")) {
                slots.remove(idx);
            } else {
                break;
            }
        }
        lay.insert("bottomRow".into(), json!(slots));

        let marks: Vec<String> = lay.get("quickMarks").and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).filter(|s| check_quick_mark(0, s).is_ok()).take(6).map(String::from).collect())
            .unwrap_or_else(|| vec!["，".into(), "。".into(), "？".into(), "！".into(), "、".into()]);
        lay.insert("quickMarks".into(), json!(marks));
    }

    if let Some(typ) = rm.get_mut("typography").and_then(Value::as_object_mut) {
        typ.retain(|k, _| matches!(k.as_str(), "fontFamily" | "fontWeight" | "keyScale" | "utilityScale" | "candidateScale" | "caseDisplay"));
        map_enum(typ, "fontFamily", norm_font_family);
        map_enum(typ, "fontWeight", norm_font_weight);
        map_enum(typ, "caseDisplay", norm_case_mode);
        clamp_f64(typ, "keyScale", 0.8, 1.25, Some(1.0));
        clamp_f64(typ, "utilityScale", 0.8, 1.2, Some(1.0));
        clamp_f64(typ, "candidateScale", 0.85, 1.25, Some(1.0));
    }

    normalize_effects_and_assets(rm, &def_val["effects"]);
}

fn normalize_effects_and_assets(rm: &mut Map<String, Value>, def_eff: &Value) {
    let default_accent = rm.get("palette").and_then(|p| p.get("light")).and_then(|l| l.get("accent")).and_then(Value::as_str).unwrap_or("#B83B5E").to_string();
    if let Some(eff) = rm.get_mut("effects").and_then(Value::as_object_mut) {
        eff.retain(|k, _| matches!(k.as_str(), "keyPopups" | "particles" | "pressEffect" | "keyLight" | "triggers" | "sound" | "scene" | "rigs" | "kinematics" | "stage"));
        let pop = eff.get("keyPopups").and_then(Value::as_bool).unwrap_or(true);
        eff.insert("keyPopups".into(), json!(pop));

        if !eff.get("particles").is_some_and(Value::is_object) {
            eff.insert("particles".into(), def_eff["particles"].clone());
        }
        if let Some(pt) = eff.get_mut("particles").and_then(Value::as_object_mut) {
            pt.retain(|k, _| matches!(k.as_str(), "kind" | "light" | "dark" | "density"));
            map_enum(pt, "kind", |s| match s {
                "petal" | "sakura" | "flower" | "leaf" => "petal",
                "sparkle" | "glitter" | "dust" | "firefly" | "shimmer" => "sparkle",
                "snow" | "flake" => "snow",
                "heart" | "love" => "heart",
                "star" | "twinkle" => "star",
                _ => "none",
            });
            clamp_f64(pt, "density", 0.25, 1.5, Some(1.0));
            for side in ["light", "dark"] {
                let mut cols: Vec<String> = pt.get(side).and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).filter_map(normalize_hex_str).take(4).collect())
                    .unwrap_or_default();
                if cols.is_empty() { cols.push(default_accent.clone()); }
                pt.insert(side.into(), json!(cols));
            }
        }
        if let Some(pe) = eff.get_mut("pressEffect").and_then(Value::as_object_mut) {
            pe.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "intensity" | "durationMs"));
            map_enum(pe, "kind", |s| match s {
                "ripple" | "wave" => "ripple",
                "neonburst" | "burst" | "neon" | "spark" => "neonBurst",
                "confetti" | "party" => "confetti",
                "spotlight" | "spot" | "halo" | "glow" => "spotlight",
                "keybounce" | "bounce" | "spring" => "keyBounce",
                _ => "none",
            });
            norm_hex_field(pe, "color", &default_accent);
            norm_opt_hex(pe, "darkColor");
            clamp_f64(pe, "intensity", 0.2, 1.5, Some(1.0));
            clamp_i64(pe, "durationMs", 120, 600, Some(260));
        }
        if let Some(kl) = eff.get_mut("keyLight").and_then(Value::as_object_mut) {
            kl.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "intensity" | "decayMs"));
            map_enum(kl, "kind", |s| match s {
                "wavecross" | "cross" => "waveCross",
                "radialwave" | "radial" | "wave" | "ripple" => "radialWave",
                "heatmap" | "heat" | "afterglow" => "heatmap",
                "barstrike" | "strike" | "laser" | "beam" => "barStrike",
                _ => "none",
            });
            norm_hex_field(kl, "color", &default_accent);
            norm_opt_hex(kl, "darkColor");
            clamp_f64(kl, "intensity", 0.2, 1.5, Some(1.0));
            clamp_i64(kl, "decayMs", 180, 1200, Some(420));
        }
        if let Some(tr) = eff.get_mut("triggers").and_then(Value::as_object_mut) {
            tr.retain(|k, _| k == "onReturn" || k == "onSpace");
            map_opt_enum(tr, "onReturn", |s| match s { "carriagesweep" | "carriage" | "sweep" => "carriageSweep", "burst" => "burst", "flash" => "flash", _ => "none" });
            map_opt_enum(tr, "onSpace", |s| match s { "wideripple" | "ripple" | "wave" => "wideRipple", "energybar" | "energy" | "bar" => "energyBar", _ => "none" });
        }
        if let Some(sd) = eff.get_mut("sound").and_then(Value::as_object_mut) {
            sd.retain(|k, _| matches!(k.as_str(), "profile" | "pitch" | "volume" | "returnBell" | "scaleMode" | "attack" | "resonance"));
            map_enum(sd, "profile", |s| match s {
                "typewriter" => "typewriter",
                "mechanical" | "clicky" | "tactile" | "switch" => "mechanical",
                "wood" | "thock" | "wooden" => "wood",
                "glass" | "crystal" => "glass",
                "bubble" | "pop" | "water" => "bubble",
                "retro8bit" | "pixel" | "8bit" | "arcade" | "chiptune" => "retro8bit",
                _ => "none",
            });
            clamp_f64(sd, "pitch", 0.7, 1.4, Some(1.0));
            clamp_f64(sd, "volume", 0.2, 1.0, Some(0.8));
            map_enum(sd, "returnBell", |s| match s { "ding" | "bell" | "ring" => "ding", "chime" => "chime", _ => "off" });
            map_opt_enum(sd, "scaleMode", |s| match s {
                "pentatonic" | "penta" | "oriental" | "zen" => "pentatonic",
                "major" | "diatonic" | "piano" => "major",
                "musicbox" | "celesta" | "chimebox" | "tine" => "musicBox",
                "kalimba" | "mbira" | "thumbpiano" => "kalimba",
                "guzheng" | "koto" | "zither" | "qin" => "guzheng",
                "hangdrum" | "handpan" | "steelpan" | "singingbowl" => "hangDrum",
                _ => "off",
            });
            map_opt_enum(sd, "attack", |s| match s {
                "crispclick" | "crisp" | "click" => "crispClick",
                "softtick" | "tick" | "soft" | "paper" => "softTick",
                "brasshammer" | "brass" | "hammer" | "metal" => "brassHammer",
                "waterdrop" | "drop" | "droplet" | "liquid" => "waterDrop",
                "pluck" | "string" | "pick" | "plectrum" => "pluck",
                _ => "none",
            });
            map_opt_enum(sd, "resonance", |s| match s {
                "woodcavity" | "wood" | "mahogany" | "bamboo" => "woodCavity",
                "porcelain" | "ceramic" | "celadon" | "jade" => "porcelain",
                "brassplate" | "brass" | "metalplate" | "aluminum" => "brassPlate",
                "crystalbowl" | "crystal" | "glass" | "bowl" => "crystalBowl",
                "hollowbox" | "box" | "gasket" | "acoustic" => "hollowBox",
                _ => "none",
            });
        }
        if let Some(kin) = eff.get_mut("kinematics").and_then(Value::as_object_mut) {
            kin.retain(|k, _| matches!(k.as_str(), "stiffness" | "damping" | "sinkDepth" | "neighborRipple" | "edgeTilt"));
            clamp_f64(kin, "stiffness", 80.0, 600.0, Some(260.0));
            clamp_f64(kin, "damping", 0.25, 1.2, Some(0.68));
            clamp_f64(kin, "sinkDepth", 0.5, 6.0, Some(2.2));
            clamp_f64(kin, "neighborRipple", 0.0, 1.0, Some(0.0));
            clamp_f64(kin, "edgeTilt", 0.0, 8.0, Some(0.0));
        }
        if let Some(sc) = eff.get_mut("scene").and_then(Value::as_object_mut) {
            sc.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "intensity" | "reactivity"));
            map_enum(sc, "kind", |s| match s {
                "typewriterrig" | "typewriter" => "typewriterRig",
                "clockwork" | "gears" | "tourbillon" | "watch" => "clockwork",
                "inkwash" | "ink" | "sumi" => "inkWash",
                "waterpond" | "pond" | "water" | "koi" => "waterPond",
                "constellation" | "stars" | "astro" => "constellation",
                "snowfall" | "snow" => "snowfall",
                _ => "none",
            });
            norm_opt_hex(sc, "color");
            norm_opt_hex(sc, "darkColor");
            clamp_f64(sc, "intensity", 0.2, 1.5, Some(1.0));
            clamp_f64(sc, "reactivity", 0.0, 1.5, Some(1.0));
        }
        if let Some(rigs) = eff.get_mut("rigs").and_then(Value::as_array_mut) {
            let mut clean_rigs = Vec::new();
            for item in rigs.iter_mut().take(MAX_RIG_NODES) {
                let Some(m) = item.as_object_mut() else { continue };
                m.retain(|k, _| matches!(k.as_str(), "kind" | "bind" | "color" | "darkColor" | "x" | "y" | "scale" | "gain" | "opacity"));
                map_enum(m, "kind", |s| match s {
                    "gaugedial" | "gauge" | "dial" | "meter" | "tach" | "tachometer" => "gaugeDial",
                    "eqbars" | "eq" | "vu" | "spectrum" | "bars" => "eqBars",
                    "pendulum" | "swing" | "clock" => "pendulum",
                    "searchlight" | "beam" | "spotlight" => "searchlight",
                    "turntable" | "vinyl" | "platter" | "disc" | "knob" => "turntable",
                    "piston" | "rod" | "valve" | "engine" => "piston",
                    "orbitring" | "orbit" | "gyro" | "ring" | "astrolabe" => "orbitRing",
                    _ => "tapeReel",
                });
                map_enum(m, "bind", |s| match s {
                    "wpm" | "speed" | "velocity" | "cpm" => "wpm",
                    "lastkeyxy" | "xy" | "pos" | "keyxy" | "cursor" | "hit" => "lastKeyXY",
                    "combo" | "streak" | "heat" | "chain" => "combo",
                    "tappulse" | "pulse" | "kick" | "impact" | "beat" => "tapPulse",
                    "time" | "clock" | "idle" | "continuous" => "time",
                    _ => "tapCount",
                });
                norm_hex_field(m, "color", &default_accent);
                norm_opt_hex(m, "darkColor");
                clamp_f64(m, "x", 0.0, 1.0, Some(0.5));
                clamp_f64(m, "y", 0.0, 1.0, Some(0.5));
                clamp_f64(m, "scale", 0.15, 2.0, Some(1.0));
                clamp_f64(m, "gain", -3.0, 3.0, Some(1.0));
                clamp_f64(m, "opacity", 0.05, 0.85, Some(0.45));
                clean_rigs.push(Value::Object(m.clone()));
            }
            *rigs = clean_rigs;
        }
        normalize_stage(eff, &default_accent);
    }

    if let Some(assets) = rm.get_mut("assets").and_then(Value::as_object_mut) {
        if let Some(cats) = assets.get_mut("cats").and_then(Value::as_object_mut) {
            cats.retain(|k, _| matches!(k.as_str(), "seating" | "style" | "scale" | "offsetX" | "sprites"));
            map_enum(cats, "seating", |s| match s { "edges" | "sides" | "corners" => "edges", "hidden" | "none" | "off" => "hidden", _ => "perched" });
            map_opt_enum(cats, "style", |s| match s {
                "sculpted" | "3d" | "clay" => "sculpted",
                "classic" | "2d" | "cloud" | "vintage" => "classic",
                "pixel" | "8bit" | "dot" => "pixel",
                "centenary" | "100" | "tuxedo" | "formal" => "centenary",
                "sakura" | "cherry" | "floral" | "kimono" => "sakura",
                _ => "auto",
            });
            if cats.get("style").and_then(Value::as_str) == Some("auto") {
                cats.remove("style");
            }
            if cats.contains_key("scale") { clamp_f64(cats, "scale", 0.65, 1.40, None); }
            if cats.contains_key("offsetX") { clamp_f64(cats, "offsetX", -0.25, 0.25, None); }
        }
    }
}

fn normalize_layers(arr: &mut Vec<Value>) {
    let mut out = Vec::new();
    let mut shapes = 0usize;
    for item in arr.iter_mut() {
        if out.len() >= MAX_VECTOR_LAYERS { break; }
        let Some(m) = item.as_object_mut() else { continue };
        let kind_raw = key_slug(m.get("kind").and_then(Value::as_str).unwrap_or(""));
        let kind = match kind_raw.as_str() {
            "radialglow" | "glow" | "halo" => "radialGlow",
            "circle" | "ring" => "circle",
            "roundedrect" | "rect" | "frame" | "box" => "roundedRect",
            "line" | "rule" => "line",
            "wave" | "sine" => "wave",
            "dots" | "polka" | "halftone" => "dots",
            "grid" | "mesh" => "grid",
            "starfield" | "stars" => "starfield",
            "aurora" | "ribbon" => "aurora",
            "caustics" | "water" => "caustics",
            "shimmer" | "sheen" | "glint" => "shimmer",
            "bokeh" | "orbs" => "bokeh",
            "scanlines" | "crt" => "scanlines",
            "repeatbars" | "bars" | "louvers" | "fins" => "repeatBars",
            _ => continue,
        };
        if matches!(kind, "circle" | "roundedRect" | "line") {
            if shapes >= MAX_SHAPE_PRIMITIVES { continue; }
            shapes += 1;
        }
        m.insert("kind".into(), json!(kind));
        norm_hex_field(m, "color", "#FFFFFF");
        norm_opt_hex(m, "darkColor");
        clamp_f64(m, "opacity", 0.01, MAX_VECTOR_OPACITY, Some(0.25));
        map_opt_enum(m, "anim", |s| match s {
            "breathe" | "breath" => "breathe",
            "drift" | "flow" | "scroll" => "drift",
            "pulse" | "beat" => "pulse",
            "keyreactive" | "reactive" | "typing" => "keyReactive",
            _ => "none",
        });
        match kind {
            "radialGlow" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "x" | "y" | "radius"));
                clamp_f64(m, "x", -0.25, 1.25, Some(0.5));
                clamp_f64(m, "y", -0.25, 1.25, Some(0.5));
                clamp_f64(m, "radius", 0.05, 1.5, Some(0.4));
            }
            "circle" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "x" | "y" | "radius" | "strokeWidth"));
                clamp_f64(m, "x", -0.25, 1.25, Some(0.5));
                clamp_f64(m, "y", -0.25, 1.25, Some(0.5));
                clamp_f64(m, "radius", 0.01, 1.0, Some(0.12));
                if m.contains_key("strokeWidth") { clamp_f64(m, "strokeWidth", 0.0, 6.0, None); }
            }
            "roundedRect" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "x" | "y" | "w" | "h" | "radius" | "strokeWidth"));
                clamp_f64(m, "x", -0.2, 1.2, Some(0.05));
                clamp_f64(m, "y", -0.2, 1.2, Some(0.05));
                clamp_f64(m, "w", 0.02, 1.2, Some(0.9));
                clamp_f64(m, "h", 0.02, 1.2, Some(0.9));
                if m.contains_key("radius") { clamp_f64(m, "radius", 0.0, 0.5, None); }
                if m.contains_key("strokeWidth") { clamp_f64(m, "strokeWidth", 0.0, 6.0, None); }
            }
            "line" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "x1" | "y1" | "x2" | "y2" | "strokeWidth"));
                clamp_f64(m, "x1", 0.0, 1.0, Some(0.0));
                clamp_f64(m, "y1", 0.0, 1.0, Some(0.5));
                clamp_f64(m, "x2", 0.0, 1.0, Some(1.0));
                clamp_f64(m, "y2", 0.0, 1.0, Some(0.5));
                clamp_f64(m, "strokeWidth", 0.5, 6.0, Some(1.0));
            }
            "wave" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "y" | "amplitude" | "frequency" | "phase"));
                clamp_f64(m, "y", 0.05, 0.95, Some(0.75));
                clamp_f64(m, "amplitude", 0.01, 0.25, Some(0.05));
                clamp_f64(m, "frequency", 0.5, 6.0, Some(2.0));
                clamp_f64(m, "phase", 0.0, 6.284, Some(0.0));
            }
            "dots" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "spacing" | "dotRadius"));
                clamp_f64(m, "spacing", 0.025, 0.25, Some(0.07));
                clamp_f64(m, "dotRadius", 0.5, 4.0, Some(1.5));
            }
            "grid" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "spacing" | "strokeWidth"));
                clamp_f64(m, "spacing", 0.03, 0.3, Some(0.08));
                clamp_f64(m, "strokeWidth", 0.5, 3.0, Some(0.75));
            }
            "starfield" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "count" | "seed"));
                clamp_i64(m, "count", 4, 80, Some(24));
                clamp_i64(m, "seed", 0, 1_000_000, Some(42));
            }
            "aurora" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "y" | "amplitude" | "frequency" | "speed"));
                clamp_f64(m, "y", 0.05, 0.95, Some(0.32));
                clamp_f64(m, "amplitude", 0.02, 0.35, Some(0.12));
                clamp_f64(m, "frequency", 0.5, 4.0, Some(1.6));
                clamp_f64(m, "speed", 0.1, 3.0, Some(0.8));
            }
            "caustics" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "spacing" | "speed"));
                clamp_f64(m, "spacing", 0.04, 0.30, Some(0.12));
                clamp_f64(m, "speed", 0.1, 3.0, Some(0.9));
            }
            "shimmer" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "angle" | "width" | "speed"));
                clamp_f64(m, "angle", 0.0, 180.0, Some(30.0));
                clamp_f64(m, "width", 0.05, 0.5, Some(0.18));
                clamp_f64(m, "speed", 0.1, 3.0, Some(0.7));
            }
            "bokeh" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "count" | "seed" | "speed"));
                clamp_i64(m, "count", 4, 32, Some(12));
                clamp_i64(m, "seed", 0, 1_000_000, Some(17));
                clamp_f64(m, "speed", 0.1, 3.0, Some(0.6));
            }
            "scanlines" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "spacing" | "strokeWidth"));
                clamp_f64(m, "spacing", 0.015, 0.12, Some(0.03));
                clamp_f64(m, "strokeWidth", 0.5, 2.5, Some(1.0));
            }
            "repeatBars" => {
                m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "opacity" | "anim" | "orientation" | "count" | "x" | "y" | "w" | "h" | "strokeWidth" | "metallic"));
                map_enum(m, "orientation", |s| if s == "horizontal" { "horizontal" } else { "vertical" });
                clamp_i64(m, "count", 4, 24, Some(14));
                clamp_f64(m, "x", 0.0, 0.95, Some(0.06));
                clamp_f64(m, "y", 0.0, 0.95, Some(0.02));
                clamp_f64(m, "w", 0.05, 1.0, Some(0.88));
                clamp_f64(m, "h", 0.05, 1.0, Some(0.96));
                clamp_f64(m, "strokeWidth", 1.0, 6.0, Some(2.5));
                let met = m.get("metallic").and_then(Value::as_bool).unwrap_or(true);
                m.insert("metallic".into(), json!(met));
            }
            _ => continue,
        }
        out.push(Value::Object(m.clone()));
    }
    *arr = out;
}

fn norm_motif_kind(s: &str) -> Option<&'static str> {
    match s {
        "mountainrange" | "mountain" | "mountains" | "peaks" | "shan" | "alps" => Some("mountainRange"),
        "moonphase" | "moon" | "crescent" | "lunar" => Some("moonPhase"),
        "wavecrest" | "waves" | "seigaiha" | "tide" | "ocean" => Some("waveCrest"),
        "sunburst" | "sun" | "rays" | "halo" => Some("sunburst"),
        "compassrose" | "compass" | "starcompass" | "nautical" => Some("compassRose"),
        "archway" | "arch" | "vault" | "arcade" | "window" => Some("archway"),
        "honeycomb" | "hex" | "hexagon" | "hexgrid" => Some("honeycomb"),
        "circuittrace" | "circuit" | "pcb" | "traces" => Some("circuitTrace"),
        "pawseal" | "paw" | "catpaw" | "neko" => Some("pawSeal"),
        "toriigate" | "torii" | "shrine" => Some("toriiGate"),
        "enamelcrest" | "crest" | "emblem" | "rosette" | "medallion" => Some("enamelCrest"),
        "lotuspetal" | "lotus" | "flower" | "blossom" => Some("lotusPetal"),
        "constellationmap" | "constellation" | "starmap" | "astrolabe" => Some("constellationMap"),
        "musicstaff" | "staff" | "score" | "notes" => Some("musicStaff"),
        "waxseal" | "seal" | "stamp" | "hanko" => Some("waxSeal"),
        "bambooleaf" | "bamboo" | "leaf" | "botanical" => Some("bambooLeaf"),
        _ => None,
    }
}

fn replace_glsl_vec_tokens(code: &str) -> String {
    let mut out = String::with_capacity(code.len() + 16);
    let mut ident = String::new();
    let flush = |ident: &mut String, out: &mut String| {
        if !ident.is_empty() {
            match ident.as_str() {
                "vec2" => out.push_str("float2"),
                "vec3" => out.push_str("float3"),
                "vec4" => out.push_str("float4"),
                other => out.push_str(other),
            }
            ident.clear();
        }
    };
    for ch in code.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            ident.push(ch);
        } else {
            flush(&mut ident, &mut out);
            out.push(ch);
        }
    }
    flush(&mut ident, &mut out);
    out
}

fn normalize_opt_shareable_shader(parent: &mut Map<String, Value>, key: &str) {
    let mut remove = false;
    if let Some(sh) = parent.get_mut(key).and_then(Value::as_object_mut) {
        sh.retain(|k, _| k == "code" || k == "opacity");
        clamp_f64(sh, "opacity", 0.05, 1.0, Some(0.8));
        if let Some(code) = sh.get("code").and_then(Value::as_str) {
            let fixed = replace_glsl_vec_tokens(code.trim());
            sh.insert("code".into(), json!(fixed));
        } else {
            remove = true;
        }
    } else if parent.contains_key(key) {
        remove = true;
    }
    if remove {
        parent.remove(key);
    }
}

fn normalize_circadian(surf: &mut Map<String, Value>) {
    let mut remove = false;
    if let Some(ci) = surf.get_mut("circadian").and_then(Value::as_object_mut) {
        ci.retain(|k, _| matches!(k.as_str(), "enabled" | "warmthShift" | "dawnTint" | "noonTint" | "duskTint" | "nightTint"));
        let en = ci.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        if !en {
            remove = true;
        } else {
            ci.insert("enabled".into(), json!(true));
            clamp_f64(ci, "warmthShift", 0.0, 1.0, Some(0.5));
            for f in ["dawnTint", "noonTint", "duskTint", "nightTint"] {
                norm_opt_hex(ci, f);
            }
        }
    } else if surf.contains_key("circadian") {
        remove = true;
    }
    if remove {
        surf.remove("circadian");
    }
}

fn normalize_motifs(arr: &mut Vec<Value>) {
    let mut out = Vec::new();
    for item in arr.iter_mut() {
        if out.len() >= MAX_MOTIFS {
            break;
        }
        let Some(m) = item.as_object_mut() else { continue };
        let Some(kind) = norm_motif_kind(&key_slug(m.get("kind").and_then(Value::as_str).unwrap_or(""))) else {
            continue;
        };
        m.retain(|k, _| matches!(k.as_str(), "kind" | "color" | "darkColor" | "x" | "y" | "scale" | "rotation" | "opacity"));
        m.insert("kind".into(), json!(kind));
        norm_hex_field(m, "color", "#8E9AAF");
        norm_opt_hex(m, "darkColor");
        clamp_f64(m, "x", -0.1, 1.1, Some(0.5));
        clamp_f64(m, "y", -0.1, 1.1, Some(0.5));
        clamp_f64(m, "scale", 0.2, 2.5, Some(1.0));
        clamp_f64(m, "rotation", -180.0, 180.0, Some(0.0));
        clamp_f64(m, "opacity", 0.05, 0.80, Some(0.35));
        out.push(Value::Object(m.clone()));
    }
    *arr = out;
}

fn normalize_key_spatial(kc: &mut Map<String, Value>) {
    let mut remove = false;
    if let Some(sp) = kc.get_mut("spatial").and_then(Value::as_object_mut) {
        sp.retain(|k, _| matches!(
            k.as_str(),
            "gradientMode" | "gradientColors" | "darkGradientColors" | "gradientStrength"
            | "zoneRule" | "zoneFill" | "darkZoneFill" | "jitterAngle" | "jitterRadius" | "handDrawn"
        ));
        if sp.contains_key("gradientMode") {
            map_enum(sp, "gradientMode", |s| match s {
                "horizontal" | "horiz" | "leftright" | "lr" | "spectrum" => "horizontal",
                "vertical" | "vert" | "topbottom" | "tb" => "vertical",
                "radial" | "center" | "ring" => "radial",
                "diagonal" | "diag" | "angled" => "diagonal",
                _ => "none",
            });
        }
        for ckey in ["gradientColors", "darkGradientColors"] {
            if let Some(arr) = sp.get(ckey).and_then(Value::as_array) {
                let cols: Vec<String> = arr.iter().filter_map(Value::as_str).filter_map(normalize_hex_str).take(4).collect();
                if cols.len() >= 2 {
                    sp.insert(ckey.into(), json!(cols));
                } else {
                    sp.remove(ckey);
                }
            } else {
                sp.remove(ckey);
            }
        }
        if sp.contains_key("gradientStrength") {
            clamp_f64(sp, "gradientStrength", 0.0, 1.0, None);
        }
        if sp.contains_key("zoneRule") {
            map_enum(sp, "zoneRule", |s| match s {
                "checkerboard" | "checker" | "chess" => "checkerboard",
                "splithands" | "ergonomic" | "leftright" | "hands" | "split" => "splitHands",
                "homerow" | "home" | "asdf" => "homeRow",
                "vowels" | "aeiou" => "vowels",
                "columnstripe" | "columns" | "stripes" | "piano" => "columnStripe",
                "outerframe" | "frame" | "border" | "mods" => "outerFrame",
                _ => "none",
            });
        }
        norm_opt_hex(sp, "zoneFill");
        norm_opt_hex(sp, "darkZoneFill");
        if sp.contains_key("jitterAngle") { clamp_f64(sp, "jitterAngle", 0.0, 1.8, None); }
        if sp.contains_key("jitterRadius") { clamp_f64(sp, "jitterRadius", 0.0, 3.0, None); }
        if sp.contains_key("handDrawn") {
            map_enum(sp, "handDrawn", |s| match s {
                "pencildouble" | "pencil" | "sketch" | "doubleline" => "pencilDouble",
                "inkbleed" | "watercolor" | "ink" | "bleed" => "inkBleed",
                "stitchstamp" | "stamp" | "washi" | "collage" | "cutout" => "stitchStamp",
                _ => "none",
            });
        }
        if sp.is_empty() {
            remove = true;
        }
    } else if kc.contains_key("spatial") {
        remove = true;
    }
    if remove {
        kc.remove("spatial");
    }
}

fn normalize_artisan(kc: &mut Map<String, Value>) {
    let mut remove = false;
    if let Some(ar) = kc.get_mut("artisan").and_then(Value::as_object_mut) {
        let valid_keys: Vec<String> = ar
            .keys()
            .filter(|k| is_override_target(k.as_str()))
            .take(MAX_ARTISAN_CAPS)
            .cloned()
            .collect();
        ar.retain(|k, _| valid_keys.contains(k));
        let mut bad = Vec::new();
        for (target, entry) in ar.iter_mut() {
            if let Some(em) = entry.as_object_mut() {
                em.retain(|k, _| matches!(k.as_str(), "motif" | "accent" | "darkAccent" | "resinDepth"));
                let mslug = key_slug(em.get("motif").and_then(Value::as_str).unwrap_or(""));
                let motif = norm_motif_kind(&mslug).unwrap_or("pawSeal");
                em.insert("motif".into(), json!(motif));
                norm_hex_field(em, "accent", "#C9A96E");
                norm_opt_hex(em, "darkAccent");
                clamp_f64(em, "resinDepth", 0.0, 1.0, Some(0.65));
            } else {
                bad.push(target.clone());
            }
        }
        for k in bad { ar.remove(&k); }
        if ar.is_empty() { remove = true; }
    } else if kc.contains_key("artisan") {
        remove = true;
    }
    if remove {
        kc.remove("artisan");
    }
}

fn normalize_popup(kc: &mut Map<String, Value>) {
    let mut remove = false;
    if let Some(pp) = kc.get_mut("popup").and_then(Value::as_object_mut) {
        pp.retain(|k, _| matches!(k.as_str(), "shape" | "fill" | "darkFill" | "text" | "darkText" | "border" | "scale"));
        map_opt_enum(pp, "shape", |s| match s {
            "rounded" | "box" | "squircle" => "rounded",
            "pill" | "capsule" => "pill",
            "pixel" | "8bit" | "sharp" => "pixel",
            _ => "teardrop",
        });
        for cf in ["fill", "darkFill", "text", "darkText", "border"] {
            norm_opt_hex(pp, cf);
        }
        if pp.contains_key("scale") {
            clamp_f64(pp, "scale", 0.8, 1.4, None);
        }
        if pp.is_empty() {
            remove = true;
        }
    } else if kc.contains_key("popup") {
        remove = true;
    }
    if remove {
        kc.remove("popup");
    }
}

fn normalize_stage(eff: &mut Map<String, Value>, default_accent: &str) {
    let mut remove = false;
    if let Some(st) = eff.get_mut("stage").and_then(Value::as_object_mut) {
        st.retain(|k, _| matches!(
            k.as_str(),
            "mechanic" | "heroSprite" | "obstacleSprite" | "bgTint" | "darkBgTint"
            | "accent" | "darkAccent" | "hazardColor" | "darkHazardColor"
            | "gravity" | "jumpStrength" | "speed" | "gapSize" | "spawnRate"
            | "showScore" | "rules"
        ));
        map_enum(st, "mechanic", |s| match s {
            "runner" | "dino" | "parkour" | "jump" | "hurdle" => "runner",
            "breakout" | "brick" | "bricks" | "arkanoid" | "pong" | "bounce" => "breakout",
            "catcher" | "catch" | "falling" | "drop" | "collect" => "catcher",
            "shooter" | "space" | "galaga" | "invader" | "shmup" => "shooter",
            "whack" | "mole" | "rhythm" | "tap" | "bubblepop" => "whack",
            "pet" | "tamagotchi" | "virtualpet" | "neko" | "aquarium" => "pet",
            "zencounter" | "muyu" | "woodfish" | "clicker" | "fidget" => "zenCounter",
            "customexpr" | "custom" | "expr" | "formula" | "script" | "sandbox" => "customExpr",
            _ => "flappy",
        });
        map_opt_enum(st, "heroSprite", |s| match s {
            "momo" | "siamese" => "momo",
            "cat" | "kitty" => "cat",
            "bird" | "chick" | "wing" => "bird",
            "ufo" | "saucer" | "alien" => "ufo",
            "rocket" | "ship" | "shuttle" => "rocket",
            "fish" | "koi" => "fish",
            "ghost" | "spirit" => "ghost",
            "slime" | "blob" | "jelly" => "slime",
            "woodfish" | "muyu" | "bell" => "woodfish",
            "paddle" | "bat" | "bar" => "paddle",
            "paw" | "hand" => "paw",
            _ => "mimimo",
        });
        map_opt_enum(st, "obstacleSprite", |s| match s {
            "bamboo" => "bamboo",
            "pillar" | "column" | "ruin" => "pillar",
            "cactus" | "tree" | "spike" => "cactus",
            "cloud" => "cloud",
            "brick" | "block" | "tile" => "brick",
            "star" => "star",
            "fish" => "fish",
            "heart" => "heart",
            "coin" | "gold" => "coin",
            "laser" | "beam" => "laser",
            "bomb" | "mine" => "bomb",
            "slime" => "slime",
            _ => "pipe",
        });
        for cf in ["bgTint", "darkBgTint", "accent", "darkAccent", "hazardColor", "darkHazardColor"] {
            norm_opt_hex(st, cf);
        }
        if !st.contains_key("accent") {
            st.insert("accent".into(), json!(default_accent));
        }
        if st.contains_key("gravity") { clamp_f64(st, "gravity", 0.2, 3.0, None); }
        if st.contains_key("jumpStrength") { clamp_f64(st, "jumpStrength", 0.2, 3.0, None); }
        if st.contains_key("speed") { clamp_f64(st, "speed", 0.3, 3.0, None); }
        if st.contains_key("gapSize") { clamp_f64(st, "gapSize", 0.15, 0.58, None); }
        if st.contains_key("spawnRate") { clamp_f64(st, "spawnRate", 0.3, 3.0, None); }
        if let Some(sc) = st.get("showScore").and_then(Value::as_bool) {
            st.insert("showScore".into(), json!(sc));
        } else {
            st.remove("showScore");
        }
        if let Some(rm) = st.get_mut("rules").and_then(Value::as_object_mut) {
            rm.retain(|k, _| matches!(k.as_str(), "init" | "tick" | "act" | "left" | "right" | "hit" | "goal"));
            let mut bad_rules = Vec::new();
            for (rk, rv) in rm.iter_mut() {
                if let Some(raw) = rv.as_str() {
                    let clean: String = raw
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || matches!(*c, ' ' | '_' | '=' | ';' | ',' | '.' | '+' | '-' | '*' | '/' | '%' | '(' | ')' | '<' | '>' | '!' | '&' | '|' | '?'))
                        .take(512)
                        .collect();
                    let trimmed = clean.trim().to_string();
                    if trimmed.is_empty() {
                        bad_rules.push(rk.clone());
                    } else {
                        *rv = json!(trimmed);
                    }
                } else {
                    bad_rules.push(rk.clone());
                }
            }
            for rk in bad_rules { rm.remove(&rk); }
            if rm.is_empty() { st.remove("rules"); }
        } else {
            st.remove("rules");
        }
    } else if eff.contains_key("stage") {
        remove = true;
    }
    if remove {
        eff.remove("stage");
    }
}
