//! Declarative Meowpuut Theme Script (`@meow 2.1` / `.meow`) formatter and parser.
//!
//! Strictly non-Turing-complete (zero variables, loops, conditionals, or executable code) and
//! structurally decoupled from user text or binary media: the grammar intentionally omits
//! `name`, `author`, `background`, `spaceMark`, `sounds`, and per-key `label` directives.
//! Every formatted script first passes through [`crate::ugc_package::anonymize_for_sharing`],
//! and every parsed script feeds directly into [`crate::ugc_schema::validate_and_rewrite`].

use serde_json::{json, Map, Value};

use crate::codec::canonical_json;
use crate::ugc_schema::THEME_SCHEMA;
use crate::{fail, limits, Code, Error, Result};

/// Header token identifying a Meowpuut declarative theme script.
pub const MEOW_SCRIPT_HEADER: &str = "@meow";
/// Free-use anti-scalping comment header emitted on every exported `.meow` script.
pub const MEOW_SCRIPT_BANNER: &str = "# 喵撲輸入法免費自訂主題配方｜嚴禁商業售賣，歡迎免費二創";

fn dsl_err(line: usize, msg: impl std::fmt::Display) -> Error {
    Error::new(Code::Malformed, format!("@meow line {line}: {msg}"))
}

fn fmt_num(v: f64) -> String {
    let rounded = (v * 1000.0).round_ties_even() / 1000.0;
    let clean = if rounded == 0.0 { 0.0 } else { rounded };
    let s = format!("{clean:.3}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_string()
}

fn fmt_pct(v: f64) -> String {
    format!("{}%", fmt_num(v * 100.0))
}

fn str_or<'a>(v: &'a Value, key: &str, fallback: &'a str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or(fallback)
}

fn f64_or(v: &Value, key: &str, fallback: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(fallback)
}

fn i64_or(v: &Value, key: &str, fallback: i64) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(fallback)
}

fn fmt_color_pair(light: &str, dark: Option<&str>) -> String {
    match dark {
        Some(dc) if !dc.is_empty() && !dc.eq_ignore_ascii_case(light) => format!("{light} / {dc}"),
        _ => light.to_string(),
    }
}

/// Formats an already-validated & anonymized canonical `theme.json` value as a `@meow 2.1` script.
pub fn format_canonical_theme(theme: &Value) -> Result<String> {
    let meta = theme.get("meta").and_then(Value::as_object).ok_or_else(|| Error::new(Code::Manifest, "missing meta"))?;
    let base = meta.get("base").and_then(Value::as_str).unwrap_or("current");
    let surf = theme.get("surface").ok_or_else(|| Error::new(Code::Manifest, "missing surface"))?;
    let pal = theme.get("palette").ok_or_else(|| Error::new(Code::Manifest, "missing palette"))?;
    let kc = theme.get("keycap").ok_or_else(|| Error::new(Code::Manifest, "missing keycap"))?;
    let lay = theme.get("layout").ok_or_else(|| Error::new(Code::Manifest, "missing layout"))?;
    let typ = theme.get("typography").ok_or_else(|| Error::new(Code::Manifest, "missing typography"))?;
    let eff = theme.get("effects").ok_or_else(|| Error::new(Code::Manifest, "missing effects"))?;

    let mut out = String::with_capacity(1024);
    out.push_str(MEOW_SCRIPT_BANNER);
    out.push('\n');
    if base == "current" {
        out.push_str("@meow 6.0\n\n");
    } else {
        out.push_str(&format!("@meow 6.0 base {base}\n\n"));
    }

    // surface
    let mat = str_or(surf, "material", "glass");
    let mat_str = match surf.get("materialStrength").and_then(Value::as_f64) {
        Some(ms) => format!("{mat} {}", fmt_pct(ms)),
        None => mat.to_string(),
    };
    let g_shape = str_or(surf, "glassShape", "capsule");
    let g_strength = str_or(surf, "glassStrength", "balanced");
    out.push_str("surface {\n");
    out.push_str(&format!("  material: {mat_str}\n"));
    out.push_str(&format!("  glass: {g_shape} {g_strength}\n"));
    if let Some(bs) = surf.get("barStyle").and_then(Value::as_str).filter(|s| *s != "capsule") {
        out.push_str(&format!("  barStyle: {bs}\n"));
    }
    if let Some(dc) = surf.get("deckCorner").and_then(Value::as_str) {
        out.push_str(&format!("  deckCorner: {dc}\n"));
    }
    if let Some(dr) = surf.get("deckRadius").and_then(Value::as_f64) {
        out.push_str(&format!("  deckRadius: {}pt\n", fmt_num(dr)));
    }
    if surf.get("barOpacity").is_some() || surf.get("barBorderWidth").is_some() {
        let mut bg_parts = Vec::new();
        if let Some(bo) = surf.get("barOpacity").and_then(Value::as_f64) {
            bg_parts.push(format!("opacity {}", fmt_pct(bo)));
        }
        if let Some(bb) = surf.get("barBorderWidth").and_then(Value::as_f64) {
            bg_parts.push(format!("border {}pt", fmt_num(bb)));
        }
        if !bg_parts.is_empty() {
            out.push_str(&format!("  barGlass: {}\n", bg_parts.join(" ")));
        }
    }
    if let Some(sh) = surf.get("shader").filter(|v| !v.is_null()) {
        let skind = str_or(sh, "kind", "none");
        if skind != "none" {
            let mut line = format!(
                "  shader: {skind} {}x speed {}x scale {}x",
                fmt_num(f64_or(sh, "intensity", 1.0)),
                fmt_num(f64_or(sh, "speed", 1.0)),
                fmt_num(f64_or(sh, "scale", 1.0)),
            );
            if let Some(t) = sh.get("tint").and_then(Value::as_str) {
                line.push(' ');
                line.push_str(&fmt_color_pair(t, sh.get("darkTint").and_then(Value::as_str)));
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    if let Some(ci) = surf.get("circadian").and_then(Value::as_object) {
        if ci.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
            let mut c_parts = vec![format!("on warmth {}", fmt_pct(ci.get("warmthShift").and_then(Value::as_f64).unwrap_or(0.5)))];
            for (jk, dk) in [("dawnTint", "dawn"), ("noonTint", "noon"), ("duskTint", "dusk"), ("nightTint", "night")] {
                if let Some(hex) = ci.get(jk).and_then(Value::as_str) {
                    c_parts.push(format!("{dk} {hex}"));
                }
            }
            out.push_str(&format!("  circadian: {}\n", c_parts.join(" ")));
        }
    }
    out.push_str("}\n\n");

    // palette light & dark
    for mode in ["light", "dark"] {
        let pm = pal.get(mode).ok_or_else(|| Error::new(Code::Manifest, format!("missing palette.{mode}")))?;
        let deck_arr = pm.get("deck").and_then(Value::as_array).ok_or_else(|| Error::new(Code::Manifest, "missing deck"))?;
        let deck_str = deck_arr.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" -> ");
        let angle = f64_or(pm, "deckAngle", 180.0);
        let pill_arr = pm.get("pill").and_then(Value::as_array).ok_or_else(|| Error::new(Code::Manifest, "missing pill"))?;
        let pill_str = pill_arr.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" -> ");

        out.push_str(&format!("palette {mode} {{\n"));
        out.push_str(&format!("  deck: {deck_str} @ {}deg\n", fmt_num(angle)));
        out.push_str(&format!(
            "  bar: {} ink {} / {}\n",
            str_or(pm, "barBg", "#FFFFFF"),
            str_or(pm, "ink", "#000000"),
            str_or(pm, "inkSecondary", "#666666")
        ));
        out.push_str(&format!("  pill: {pill_str} text {}\n", str_or(pm, "pillText", "#FFFFFF")));
        out.push_str(&format!(
            "  keys: {} util {} text {} border {} accent {}\n",
            str_or(pm, "keyChar", "#FFFFFF"),
            str_or(pm, "keyUtility", "#E5E5E5"),
            str_or(pm, "keyText", "#000000"),
            str_or(pm, "keyBorder", "#CCCCCC"),
            str_or(pm, "accent", "#B83B5E"),
        ));
        out.push_str("}\n\n");
    }

    // keycap
    out.push_str("keycap {\n");
    let shape_part = kc.get("shape").and_then(Value::as_str).map(|s| format!("shape {s} ")).unwrap_or_default();
    let rim_part = kc.get("rim").and_then(Value::as_str).filter(|s| *s != "none").map(|s| format!("rim {s} ")).unwrap_or_default();
    let profile_part = kc.get("profile").and_then(Value::as_str).filter(|s| *s != "flat").map(|s| format!("profile {s} ")).unwrap_or_default();
    out.push_str(&format!(
        "  style: {shape_part}{rim_part}{profile_part}r {} opacity {} shadow {} border {}pt press {}\n",
        fmt_num(f64_or(kc, "cornerRadius", 8.0)),
        fmt_pct(f64_or(kc, "opacity", 0.94)),
        fmt_pct(f64_or(kc, "shadow", 0.35)),
        fmt_num(f64_or(kc, "borderWidth", 0.5)),
        str_or(kc, "pressStyle", "tint"),
    ));
    if let Some(sc) = kc.get("sculpt").and_then(Value::as_object) {
        let mut parts = Vec::new();
        if let Some(d) = sc.get("depth").and_then(Value::as_f64) {
            parts.push(format!("depth {}pt", fmt_num(d)));
        }
        if let Some(c) = sc.get("skirtColor").and_then(Value::as_str) {
            parts.push(format!("skirt {}", fmt_color_pair(c, sc.get("darkSkirtColor").and_then(Value::as_str))));
        }
        if let Some(la) = sc.get("lightAngle").and_then(Value::as_f64) {
            parts.push(format!("light {}deg", fmt_num(la)));
        }
        if let Some(ls) = sc.get("legendStyle").and_then(Value::as_str).filter(|s| *s != "flat") {
            parts.push(format!("legend {ls}"));
        }
        if let Some(orn) = sc.get("ornament").and_then(Value::as_str).filter(|s| *s != "none") {
            parts.push(format!("ornament {orn}"));
        }
        if let Some(sub) = sc.get("subsurface").and_then(Value::as_f64).filter(|s| *s > 0.0) {
            parts.push(format!("subsurface {}", fmt_pct(sub)));
        }
        if !parts.is_empty() {
            out.push_str(&format!("  sculpt: {}\n", parts.join(" ")));
        }
    }
    if let Some(sp) = kc.get("spatial").and_then(Value::as_object) {
        let mut sp_parts = Vec::new();
        if let Some(gm) = sp.get("gradientMode").and_then(Value::as_str).filter(|s| *s != "none") {
            sp_parts.push(format!("gradient {gm}"));
            if let Some(gc) = sp.get("gradientColors").and_then(Value::as_array) {
                let l_str = gc.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                if let Some(dgc) = sp.get("darkGradientColors").and_then(Value::as_array) {
                    let d_str = dgc.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                    sp_parts.push(format!("[{l_str}] / [{d_str}]"));
                } else {
                    sp_parts.push(format!("[{l_str}]"));
                }
            }
            sp_parts.push(fmt_pct(sp.get("gradientStrength").and_then(Value::as_f64).unwrap_or(0.65)));
        }
        if let Some(zr) = sp.get("zoneRule").and_then(Value::as_str).filter(|s| *s != "none") {
            sp_parts.push(format!("zone {zr}"));
            if let Some(zf) = sp.get("zoneFill").and_then(Value::as_str) {
                sp_parts.push(fmt_color_pair(zf, sp.get("darkZoneFill").and_then(Value::as_str)));
            }
        }
        if let Some(ja) = sp.get("jitterAngle").and_then(Value::as_f64).filter(|v| *v > 0.0) {
            sp_parts.push(format!("jitter {}deg", fmt_num(ja)));
        }
        if let Some(jr) = sp.get("jitterRadius").and_then(Value::as_f64).filter(|v| *v > 0.0) {
            sp_parts.push(format!("r {}pt", fmt_num(jr)));
        }
        if let Some(hd) = sp.get("handDrawn").and_then(Value::as_str).filter(|s| *s != "none") {
            sp_parts.push(format!("hand {hd}"));
        }
        if !sp_parts.is_empty() {
            out.push_str(&format!("  spatial: {}\n", sp_parts.join(" ")));
        }
    }
    if let Some(ars) = kc.get("artisan").and_then(Value::as_object) {
        for (target, entry) in ars {
            let Some(em) = entry.as_object() else { continue };
            let motif = em.get("motif").and_then(Value::as_str).unwrap_or("pawSeal");
            let acc = fmt_color_pair(
                em.get("accent").and_then(Value::as_str).unwrap_or("#C9A96E"),
                em.get("darkAccent").and_then(Value::as_str),
            );
            let resin = fmt_pct(em.get("resinDepth").and_then(Value::as_f64).unwrap_or(0.65));
            out.push_str(&format!("  artisan {target} {{ motif {motif} accent {acc} resin {resin} }}\n"));
        }
    }
    if let Some(pp) = kc.get("popup").and_then(Value::as_object) {
        let mut p_parts = Vec::new();
        if let Some(sh) = pp.get("shape").and_then(Value::as_str) {
            p_parts.push(sh.to_string());
        }
        if let Some(f) = pp.get("fill").and_then(Value::as_str) {
            p_parts.push(format!("fill {}", fmt_color_pair(f, pp.get("darkFill").and_then(Value::as_str))));
        }
        if let Some(t) = pp.get("text").and_then(Value::as_str) {
            p_parts.push(format!("text {}", fmt_color_pair(t, pp.get("darkText").and_then(Value::as_str))));
        }
        if let Some(b) = pp.get("border").and_then(Value::as_str) {
            p_parts.push(format!("border {b}"));
        }
        if let Some(s) = pp.get("scale").and_then(Value::as_f64) {
            p_parts.push(format!("scale {}", fmt_pct(s)));
        }
        if !p_parts.is_empty() {
            out.push_str(&format!("  popup: {}\n", p_parts.join(" ")));
        }
    }
    if let Some(ovs) = kc.get("overrides").and_then(Value::as_object) {
        let mut ordered: Vec<(&String, &Value)> = ovs.iter().collect();
        ordered.sort_by_key(|(target, _)| (crate::ugc_schema::override_emit_rank(target), (*target).as_str()));
        for (target, entry) in ordered {
            let Some(em) = entry.as_object() else { continue };
            let mut parts = Vec::new();
            if let Some(f1) = em.get("fill").and_then(Value::as_str) {
                if let Some(f2) = em.get("fill2").and_then(Value::as_str) {
                    parts.push(format!("fill {f1} -> {f2}"));
                } else {
                    parts.push(format!("fill {f1}"));
                }
            } else if let Some(f2) = em.get("fill2").and_then(Value::as_str) {
                parts.push(format!("fill2 {f2}"));
            }
            if let Some(t) = em.get("text").and_then(Value::as_str) {
                parts.push(format!("text {t}"));
            }
            if let Some(b) = em.get("border").and_then(Value::as_str) {
                parts.push(format!("border {b}"));
            }
            if let Some(g) = em.get("glow").and_then(Value::as_str) {
                parts.push(format!("glow {g}"));
            }
            if let Some(r) = em.get("cornerRadius").and_then(Value::as_f64) {
                parts.push(format!("r {}", fmt_num(r)));
            }
            if !parts.is_empty() {
                out.push_str(&format!("  override {target} {{ {} }}\n", parts.join(" ")));
            }
        }
    }
    out.push_str("}\n\n");

    // optional decorative geometric layers
    if let Some(layers) = surf.get("layers").and_then(Value::as_array) {
        if !layers.is_empty() {
            out.push_str("layers {\n");
            for layer in layers {
                let kind = str_or(layer, "kind", "");
                let colors = fmt_color_pair(str_or(layer, "color", "#FFFFFF"), layer.get("darkColor").and_then(Value::as_str));
                let op = fmt_pct(f64_or(layer, "opacity", 0.25));
                let anim_part = layer
                    .get("anim")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && *s != "none")
                    .map(|a| format!(" anim {a}"))
                    .unwrap_or_default();
                let line = match kind {
                    "radialGlow" => format!(
                        "  radialGlow at {} {} r {}{anim_part} {colors} @ {op}\n",
                        fmt_pct(f64_or(layer, "x", 0.5)),
                        fmt_pct(f64_or(layer, "y", 0.5)),
                        fmt_pct(f64_or(layer, "radius", 0.4)),
                    ),
                    "circle" => {
                        let sw = layer
                            .get("strokeWidth")
                            .and_then(Value::as_f64)
                            .map(|w| format!(" stroke {}pt", fmt_num(w)))
                            .unwrap_or_default();
                        format!(
                            "  circle at {} {} r {}{sw}{anim_part} {colors} @ {op}\n",
                            fmt_pct(f64_or(layer, "x", 0.5)),
                            fmt_pct(f64_or(layer, "y", 0.5)),
                            fmt_pct(f64_or(layer, "radius", 0.12)),
                        )
                    }
                    "roundedRect" => {
                        let rad = layer
                            .get("radius")
                            .and_then(Value::as_f64)
                            .map(|r| format!(" r {}", fmt_pct(r)))
                            .unwrap_or_default();
                        let sw = layer
                            .get("strokeWidth")
                            .and_then(Value::as_f64)
                            .map(|w| format!(" stroke {}pt", fmt_num(w)))
                            .unwrap_or_default();
                        format!(
                            "  roundedRect at {} {} size {} {}{rad}{sw}{anim_part} {colors} @ {op}\n",
                            fmt_pct(f64_or(layer, "x", 0.05)),
                            fmt_pct(f64_or(layer, "y", 0.05)),
                            fmt_pct(f64_or(layer, "w", 0.9)),
                            fmt_pct(f64_or(layer, "h", 0.9)),
                        )
                    }
                    "line" => format!(
                        "  line from {} {} to {} {} stroke {}pt{anim_part} {colors} @ {op}\n",
                        fmt_pct(f64_or(layer, "x1", 0.0)),
                        fmt_pct(f64_or(layer, "y1", 0.5)),
                        fmt_pct(f64_or(layer, "x2", 1.0)),
                        fmt_pct(f64_or(layer, "y2", 0.5)),
                        fmt_num(f64_or(layer, "strokeWidth", 1.0)),
                    ),
                    "wave" => format!(
                        "  wave y {} amp {} freq {} phase {}{anim_part} {colors} @ {op}\n",
                        fmt_pct(f64_or(layer, "y", 0.75)),
                        fmt_pct(f64_or(layer, "amplitude", 0.05)),
                        fmt_num(f64_or(layer, "frequency", 2.0)),
                        fmt_num(f64_or(layer, "phase", 0.0)),
                    ),
                    "dots" => format!(
                        "  dots spacing {} r {}pt{anim_part} {colors} @ {op}\n",
                        fmt_pct(f64_or(layer, "spacing", 0.07)),
                        fmt_num(f64_or(layer, "dotRadius", 1.5)),
                    ),
                    "grid" => format!(
                        "  grid spacing {} stroke {}pt{anim_part} {colors} @ {op}\n",
                        fmt_pct(f64_or(layer, "spacing", 0.08)),
                        fmt_num(f64_or(layer, "strokeWidth", 0.75)),
                    ),
                    "starfield" => format!(
                        "  starfield count {} seed {}{anim_part} {colors} @ {op}\n",
                        i64_or(layer, "count", 24),
                        i64_or(layer, "seed", 42),
                    ),
                    "aurora" => format!(
                        "  aurora y {} amp {} freq {} speed {}x{anim_part} {colors} @ {op}\n",
                        fmt_pct(f64_or(layer, "y", 0.32)),
                        fmt_pct(f64_or(layer, "amplitude", 0.12)),
                        fmt_num(f64_or(layer, "frequency", 1.6)),
                        fmt_num(f64_or(layer, "speed", 0.8)),
                    ),
                    "caustics" => format!(
                        "  caustics spacing {} speed {}x{anim_part} {colors} @ {op}\n",
                        fmt_pct(f64_or(layer, "spacing", 0.12)),
                        fmt_num(f64_or(layer, "speed", 0.9)),
                    ),
                    "shimmer" => format!(
                        "  shimmer angle {}deg width {} speed {}x{anim_part} {colors} @ {op}\n",
                        fmt_num(f64_or(layer, "angle", 30.0)),
                        fmt_pct(f64_or(layer, "width", 0.18)),
                        fmt_num(f64_or(layer, "speed", 0.7)),
                    ),
                    "bokeh" => format!(
                        "  bokeh count {} seed {} speed {}x{anim_part} {colors} @ {op}\n",
                        i64_or(layer, "count", 12),
                        i64_or(layer, "seed", 17),
                        fmt_num(f64_or(layer, "speed", 0.6)),
                    ),
                    "scanlines" => format!(
                        "  scanlines spacing {} stroke {}pt{anim_part} {colors} @ {op}\n",
                        fmt_pct(f64_or(layer, "spacing", 0.03)),
                        fmt_num(f64_or(layer, "strokeWidth", 1.0)),
                    ),
                    "repeatBars" => format!(
                        "  repeatBars {} count {} at {} {} size {} {} stroke {}pt {}{anim_part} {colors} @ {op}\n",
                        str_or(layer, "orientation", "vertical"),
                        i64_or(layer, "count", 14),
                        fmt_pct(f64_or(layer, "x", 0.06)),
                        fmt_pct(f64_or(layer, "y", 0.02)),
                        fmt_pct(f64_or(layer, "w", 0.88)),
                        fmt_pct(f64_or(layer, "h", 0.96)),
                        fmt_num(f64_or(layer, "strokeWidth", 2.5)),
                        if layer.get("metallic").and_then(Value::as_bool).unwrap_or(true) { "metallic" } else { "flat" },
                    ),
                    _ => continue,
                };
                out.push_str(&line);
            }
            out.push_str("}\n\n");
        }
    }

    // optional parametric CSG/SDF motifs (@meow 6.0)
    if let Some(motifs) = surf.get("motifs").and_then(Value::as_array) {
        if !motifs.is_empty() {
            out.push_str("motifs {\n");
            for m in motifs {
                let kind = str_or(m, "kind", "mountainRange");
                let x = fmt_pct(f64_or(m, "x", 0.5));
                let y = fmt_pct(f64_or(m, "y", 0.5));
                let scale = fmt_num(f64_or(m, "scale", 1.0));
                let rot = fmt_num(f64_or(m, "rotation", 0.0));
                let colors = fmt_color_pair(
                    str_or(m, "color", "#8E9AAF"),
                    m.get("darkColor").and_then(Value::as_str),
                );
                let op = fmt_pct(f64_or(m, "opacity", 0.35));
                out.push_str(&format!(
                    "  {kind} at {x} {y} scale {scale}x rot {rot}deg {colors} @ {op}\n"
                ));
            }
            out.push_str("}\n\n");
        }
    }

    // optional shareable pure-math GPU shaders (@meow 6.0)
    if let Some(ds) = surf.get("deckShader").and_then(Value::as_object) {
        if let Some(code) = ds.get("code").and_then(Value::as_str) {
            let op = fmt_pct(ds.get("opacity").and_then(Value::as_f64).unwrap_or(0.8));
            out.push_str(&format!("deckShader @ {op} {{\n"));
            for ln in code.lines() {
                out.push_str("  ");
                out.push_str(ln);
                out.push('\n');
            }
            out.push_str("}\n\n");
        }
    }
    if let Some(cs) = kc.get("capShader").and_then(Value::as_object) {
        if let Some(code) = cs.get("code").and_then(Value::as_str) {
            let op = fmt_pct(cs.get("opacity").and_then(Value::as_f64).unwrap_or(0.8));
            out.push_str(&format!("capShader @ {op} {{\n"));
            for ln in code.lines() {
                out.push_str("  ");
                out.push_str(ln);
                out.push('\n');
            }
            out.push_str("}\n\n");
        }
    }

    // optional composable physics/telemetry rigs (@meow 5.0)
    if let Some(rigs) = eff.get("rigs").and_then(Value::as_array) {
        if !rigs.is_empty() {
            out.push_str("rigs {\n");
            for node in rigs {
                let kind = str_or(node, "kind", "tapeReel");
                let bind = str_or(node, "bind", "tapCount");
                let x = fmt_pct(f64_or(node, "x", 0.5));
                let y = fmt_pct(f64_or(node, "y", 0.5));
                let scale = fmt_num(f64_or(node, "scale", 1.0));
                let gain = fmt_num(f64_or(node, "gain", 1.0));
                let colors = fmt_color_pair(
                    str_or(node, "color", "#C8A96E"),
                    node.get("darkColor").and_then(Value::as_str),
                );
                let op = fmt_pct(f64_or(node, "opacity", 0.45));
                out.push_str(&format!(
                    "  {kind} bind {bind} at {x} {y} scale {scale}x gain {gain}x {colors} @ {op}\n"
                ));
            }
            out.push_str("}\n\n");
        }
    }

    // optional playable arcade/physics micro-stage (@meow 7.0)
    if let Some(st) = eff.get("stage").and_then(Value::as_object) {
        out.push_str("stage {\n");
        let mech = st.get("mechanic").and_then(Value::as_str).unwrap_or("flappy");
        let mut head = format!("  mechanic: {mech}");
        if let Some(hs) = st.get("heroSprite").and_then(Value::as_str) {
            head.push_str(&format!(" hero {hs}"));
        }
        if let Some(os) = st.get("obstacleSprite").and_then(Value::as_str) {
            head.push_str(&format!(" obstacle {os}"));
        }
        if let Some(sc) = st.get("showScore").and_then(Value::as_bool) {
            head.push_str(&format!(" score {}", if sc { "on" } else { "off" }));
        }
        out.push_str(&head);
        out.push('\n');
        let mut phys = Vec::new();
        if let Some(g) = st.get("gravity").and_then(Value::as_f64) { phys.push(format!("gravity {}x", fmt_num(g))); }
        if let Some(j) = st.get("jumpStrength").and_then(Value::as_f64) { phys.push(format!("jump {}x", fmt_num(j))); }
        if let Some(s) = st.get("speed").and_then(Value::as_f64) { phys.push(format!("speed {}x", fmt_num(s))); }
        if let Some(gp) = st.get("gapSize").and_then(Value::as_f64) { phys.push(format!("gap {}", fmt_pct(gp))); }
        if let Some(sp) = st.get("spawnRate").and_then(Value::as_f64) { phys.push(format!("spawn {}x", fmt_num(sp))); }
        if !phys.is_empty() {
            out.push_str(&format!("  physics: {}\n", phys.join(" ")));
        }
        let mut cols = Vec::new();
        if let Some(bg) = st.get("bgTint").and_then(Value::as_str) {
            cols.push(format!("sky {}", fmt_color_pair(bg, st.get("darkBgTint").and_then(Value::as_str))));
        }
        if let Some(ac) = st.get("accent").and_then(Value::as_str) {
            cols.push(format!("accent {}", fmt_color_pair(ac, st.get("darkAccent").and_then(Value::as_str))));
        }
        if let Some(hz) = st.get("hazardColor").and_then(Value::as_str) {
            cols.push(format!("hazard {}", fmt_color_pair(hz, st.get("darkHazardColor").and_then(Value::as_str))));
        }
        if !cols.is_empty() {
            out.push_str(&format!("  colors: {}\n", cols.join(" ")));
        }
        if let Some(rules) = st.get("rules").and_then(Value::as_object) {
            for rf in ["init", "tick", "act", "left", "right", "hit", "goal"] {
                if let Some(expr) = rules.get(rf).and_then(Value::as_str) {
                    out.push_str(&format!("  {rf}: {expr}\n"));
                }
            }
        }
        out.push_str("}\n\n");
    }

    // effects
    out.push_str("effects {\n");
    let popups = eff.get("keyPopups").and_then(Value::as_bool).unwrap_or(true);
    out.push_str(&format!("  popups: {}\n", if popups { "on" } else { "off" }));
    if let Some(pe) = eff.get("pressEffect").filter(|v| !v.is_null()) {
        let pkind = str_or(pe, "kind", "none");
        let pcolors = fmt_color_pair(str_or(pe, "color", "#B83B5E"), pe.get("darkColor").and_then(Value::as_str));
        let intensity = fmt_num(f64_or(pe, "intensity", 1.0));
        let dur = i64_or(pe, "durationMs", 260);
        out.push_str(&format!("  press: {pkind} {pcolors} {intensity}x {dur}ms\n"));
    }
    if let Some(kl) = eff.get("keyLight").filter(|v| !v.is_null()) {
        let kkind = str_or(kl, "kind", "none");
        if kkind != "none" {
            let kcolors = fmt_color_pair(str_or(kl, "color", "#B83B5E"), kl.get("darkColor").and_then(Value::as_str));
            let intensity = fmt_num(f64_or(kl, "intensity", 1.0));
            let decay = i64_or(kl, "decayMs", 420);
            out.push_str(&format!("  keyLight: {kkind} {kcolors} {intensity}x {decay}ms\n"));
        }
    }
    if let Some(tr) = eff.get("triggers").and_then(Value::as_object) {
        let mut parts = Vec::new();
        if let Some(r) = tr.get("onReturn").and_then(Value::as_str).filter(|s| *s != "none") {
            parts.push(format!("return {r}"));
        }
        if let Some(s) = tr.get("onSpace").and_then(Value::as_str).filter(|s| *s != "none") {
            parts.push(format!("space {s}"));
        }
        if !parts.is_empty() {
            out.push_str(&format!("  triggers: {}\n", parts.join(" ")));
        }
    }
    if let Some(sd) = eff.get("sound").filter(|v| !v.is_null()) {
        let prof = str_or(sd, "profile", "none");
        if prof != "none" {
            let pitch = fmt_num(f64_or(sd, "pitch", 1.0));
            let vol = fmt_pct(f64_or(sd, "volume", 0.8));
            let bell = str_or(sd, "returnBell", "off");
            let mut line = format!("  sound: {prof} pitch {pitch}x vol {vol} bell {bell}");
            if let Some(sc) = sd.get("scaleMode").and_then(Value::as_str).filter(|s| *s != "off") {
                line.push_str(&format!(" scale {sc}"));
            }
            if let Some(at) = sd.get("attack").and_then(Value::as_str).filter(|s| *s != "none") {
                line.push_str(&format!(" attack {at}"));
            }
            if let Some(rs) = sd.get("resonance").and_then(Value::as_str).filter(|s| *s != "none") {
                line.push_str(&format!(" body {rs}"));
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    if let Some(kin) = eff.get("kinematics").and_then(Value::as_object) {
        let st = fmt_num(kin.get("stiffness").and_then(Value::as_f64).unwrap_or(260.0));
        let dm = fmt_num(kin.get("damping").and_then(Value::as_f64).unwrap_or(0.68));
        let sk = fmt_num(kin.get("sinkDepth").and_then(Value::as_f64).unwrap_or(2.2));
        let rp = fmt_pct(kin.get("neighborRipple").and_then(Value::as_f64).unwrap_or(0.0));
        let tl = fmt_num(kin.get("edgeTilt").and_then(Value::as_f64).unwrap_or(0.0));
        out.push_str(&format!(
            "  kinematics: stiffness {st} damping {dm} sink {sk}pt ripple {rp} tilt {tl}deg\n"
        ));
    }
    if let Some(sc) = eff.get("scene").filter(|v| !v.is_null()) {
        let skind = str_or(sc, "kind", "none");
        if skind != "none" {
            let mut line = format!(
                "  scene: {skind} {}x react {}x",
                fmt_num(f64_or(sc, "intensity", 1.0)),
                fmt_num(f64_or(sc, "reactivity", 1.0)),
            );
            if let Some(c) = sc.get("color").and_then(Value::as_str) {
                line.push(' ');
                line.push_str(&fmt_color_pair(c, sc.get("darkColor").and_then(Value::as_str)));
            }
            out.push_str(&line);
            out.push('\n');
        }
    }
    if let Some(pt) = eff.get("particles") {
        let pkind = str_or(pt, "kind", "none");
        let density = fmt_num(f64_or(pt, "density", 1.0));
        let light = pt
            .get("light")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .unwrap_or_else(|| "#E8839B".into());
        let dark = pt
            .get("dark")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
            .unwrap_or_else(|| "#F4A8B8".into());
        out.push_str(&format!("  particles: {pkind} {density}x [{light}] / [{dark}]\n"));
    }
    if let Some(cats_obj) = theme
        .get("assets")
        .and_then(|a| a.get("cats"))
        .and_then(Value::as_object)
    {
        if let Some(seating) = cats_obj.get("seating").and_then(Value::as_str) {
            let mut cline = format!("  cats: {seating}");
            if let Some(st) = cats_obj.get("style").and_then(Value::as_str).filter(|s| *s != "auto") {
                cline.push_str(&format!(" style {st}"));
            }
            if let Some(sc) = cats_obj.get("scale").and_then(Value::as_f64) {
                cline.push_str(&format!(" scale {}", fmt_pct(sc)));
            }
            if let Some(ox) = cats_obj.get("offsetX").and_then(Value::as_f64) {
                cline.push_str(&format!(" offset {}", fmt_pct(ox)));
            }
            cline.push('\n');
            out.push_str(&cline);
        }
    }
    out.push_str("}\n\n");

    // layout
    out.push_str("layout {\n");
    if lay.get("deckMode").is_some() || lay.get("stageRatio").is_some() {
        let dm = lay.get("deckMode").and_then(Value::as_str).unwrap_or("standard");
        let mut dline = format!("  deckMode: {dm}");
        if let Some(sr) = lay.get("stageRatio").and_then(Value::as_f64) {
            dline.push_str(&format!(" stage {}", fmt_pct(sr)));
        }
        dline.push('\n');
        out.push_str(&dline);
    }
    let dh = i64_or(lay, "keyHeightDelta", 0);
    let dh_str = if dh >= 0 { format!("+{dh}") } else { format!("{dh}") };
    out.push_str(&format!(
        "  metrics: height {dh_str}pt gap {}pt / {}pt margin {}pt bottom {}pt\n",
        fmt_num(f64_or(lay, "keyGap", 5.0)),
        fmt_num(f64_or(lay, "rowGap", 10.0)),
        fmt_num(f64_or(lay, "sideMargin", 4.0)),
        fmt_num(f64_or(lay, "bottomOffset", 0.0)),
    ));
    let row = lay
        .get("bottomRow")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
        .unwrap_or_else(|| "symbols toggleLang space return".into());
    out.push_str(&format!("  row: {row}\n"));
    let marks = lay
        .get("quickMarks")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
        .unwrap_or_default();
    if marks.is_empty() {
        out.push_str("  marks:\n");
    } else {
        out.push_str(&format!("  marks: {marks}\n"));
    }
    out.push_str("}\n\n");

    // typography
    out.push_str("type {\n");
    out.push_str(&format!(
        "  font: {} {} {} scale {} / {} / {}\n",
        str_or(typ, "fontFamily", "system"),
        str_or(typ, "fontWeight", "regular"),
        str_or(typ, "caseDisplay", "auto"),
        fmt_pct(f64_or(typ, "keyScale", 1.0)),
        fmt_pct(f64_or(typ, "utilityScale", 1.0)),
        fmt_pct(f64_or(typ, "candidateScale", 1.0)),
    ));
    out.push_str("}\n");

    Ok(out)
}

/// Returns `true` when `raw` appears to contain a `@meow` theme script.
pub fn looks_like_meow_script(raw: &str) -> bool {
    extract_script_body(raw).is_some()
}

/// Extracts the `@meow ...` script body from raw text, tolerating chat text and ``` fences.
/// The `@meow` script inside `raw`: from its header line, out of a ``` fence or chat text around it.
pub fn extract_script_body(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Check inside fenced ``` blocks first (e.g. ```meow ... ```).
    let mut search = trimmed;
    while let Some(fence_start) = search.find("```") {
        let after = &search[fence_start + 3..];
        let body_start = after.find('\n').map(|i| i + 1).unwrap_or(0);
        let rest = &after[body_start..];
        if let Some(fence_end) = rest.find("```") {
            let inside = rest[..fence_end].trim();
            if let Some(pos) = find_header_line(inside) {
                return Some(&inside[pos..]);
            }
            search = &rest[fence_end + 3..];
        } else {
            break;
        }
    }
    let pos = find_header_line(trimmed)?;
    Some(&trimmed[pos..])
}

fn find_header_line(text: &str) -> Option<usize> {
    let mut offset = 0usize;
    for line in text.split_inclusive('\n') {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix(MEOW_SCRIPT_HEADER).or_else(|| t.strip_prefix("＠meow")) {
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                let lead = line.len() - t.len();
                return Some(offset + lead);
            }
        }
        offset += line.len();
    }
    None
}

/// Folds full-width structural punctuation (`U+FF01..=U+FF5E` punctuation, `U+3000` space,
/// and `『`/`』` block delimiters) into ASCII before `@meow` 6.0 line parsing (B-15),
/// strictly preserving `marks:` glyph content and quoted string literals.
fn fold_fullwidth_line(raw_line: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    if raw_line.is_ascii() {
        return Cow::Borrowed(raw_line);
    }
    let trimmed = raw_line.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\u{3000}');
    if let Some(after_marks) = trimmed.strip_prefix("marks") {
        let after_ws = after_marks.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\u{3000}');
        if let Some(glyphs) = after_ws.strip_prefix(':').or_else(|| after_ws.strip_prefix('：')) {
            let mut out = String::with_capacity(6 + glyphs.len());
            out.push_str("marks:");
            out.push_str(glyphs);
            return Cow::Owned(out);
        }
    }
    let mut out = String::with_capacity(raw_line.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in raw_line.chars() {
        if let Some(q) = quote {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                out.push(ch);
            }
            '\u{3000}' => out.push(' '),
            '『' => out.push('{'),
            '』' => out.push('}'),
            '\u{FF01}'..='\u{FF5E}' => {
                let ascii = char::from_u32(u32::from(ch) - 0xFEE0).unwrap_or(ch);
                if ascii.is_ascii_punctuation() && ascii != '"' && ascii != '\'' {
                    out.push(ascii);
                } else {
                    out.push(ch);
                }
            }
            _ => out.push(ch),
        }
    }
    Cow::Owned(out)
}

fn strip_comment(line: &str) -> &str {
    // Strip `//` comments and `#` comments when NOT starting a `#RGB`, `#RRGGBB`, or `#RRGGBBAA` hex color.
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' && (i == 0 || bytes[i - 1].is_ascii_whitespace()) {
            return &line[..i];
        }
        if bytes[i] == b'#' {
            let prev_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
            let mut hex_len = 0usize;
            while i + 1 + hex_len < bytes.len() && bytes[i + 1 + hex_len].is_ascii_hexdigit() {
                hex_len += 1;
            }
            let end_i = i + 1 + hex_len;
            let boundary_ok = end_i == bytes.len() || !bytes[end_i].is_ascii_alphanumeric();
            let is_hex = matches!(hex_len, 3 | 6 | 8) && boundary_ok;
            if prev_ok && !is_hex {
                return &line[..i];
            }
        }
    }
    line
}

fn clean_num_tok(tok: &str) -> &str {
    tok.trim().trim_end_matches([',', ';'])
}

fn parse_f64_token(tok: &str, line: usize, suffix: &str) -> Result<f64> {
    let t = clean_num_tok(tok);
    let stripped = t
        .strip_suffix(suffix)
        .or_else(|| t.strip_suffix("pt"))
        .or_else(|| t.strip_suffix("px"))
        .or_else(|| t.strip_suffix("deg"))
        .or_else(|| t.strip_suffix("rad"))
        .or_else(|| t.strip_suffix('x'))
        .or_else(|| t.strip_suffix('%'))
        .unwrap_or(t);
    stripped.parse::<f64>().map_err(|_| dsl_err(line, format!("invalid number {tok:?}")))
}

fn parse_pct_or_unit(tok: &str, line: usize) -> Result<f64> {
    let t = clean_num_tok(tok);
    if let Some(s) = t.strip_suffix('%') {
        let v = s.parse::<f64>().map_err(|_| dsl_err(line, format!("invalid percent {tok:?}")))?;
        Ok((v / 100.0 * 1000.0).round_ties_even() / 1000.0)
    } else {
        let stripped = t.strip_suffix('x').or_else(|| t.strip_suffix("pt")).or_else(|| t.strip_suffix("px")).unwrap_or(t);
        let v = stripped.parse::<f64>().map_err(|_| dsl_err(line, format!("invalid number {tok:?}")))?;
        let unit = if v > 2.0 && v <= 150.0 { v / 100.0 } else { v };
        Ok((unit * 1000.0).round_ties_even() / 1000.0)
    }
}

fn parse_i64_token(tok: &str, line: usize, suffix: &str) -> Result<i64> {
    let t = clean_num_tok(tok);
    if suffix == "ms" {
        if let Some(sec_s) = t.strip_suffix('s').filter(|s| !s.ends_with('m')) {
            let secs = sec_s.parse::<f64>().map_err(|_| dsl_err(line, format!("invalid duration {tok:?}")))?;
            return Ok((secs * 1000.0).round() as i64);
        }
    }
    let stripped = t
        .strip_suffix(suffix)
        .or_else(|| t.strip_suffix("pt"))
        .or_else(|| t.strip_suffix("px"))
        .or_else(|| t.strip_suffix("ms"))
        .unwrap_or(t);
    if let Ok(iv) = stripped.parse::<i64>() {
        return Ok(iv);
    }
    let fv = stripped.parse::<f64>().map_err(|_| dsl_err(line, format!("invalid integer {tok:?}")))?;
    Ok(fv.round() as i64)
}

fn is_hex_tok(tok: &str) -> bool {
    crate::ugc_normalize::normalize_hex_str(tok).is_some()
}

fn parse_hex_list(s: &str, line: usize) -> Result<Vec<String>> {
    let inner = s.trim().trim_start_matches('[').trim_end_matches(']').trim();
    if inner.is_empty() {
        return Err(dsl_err(line, "empty color list"));
    }
    let mut out = Vec::new();
    for part in inner.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()) {
        let Some(norm) = crate::ugc_normalize::normalize_hex_str(part) else {
            return Err(dsl_err(line, format!("expected #RRGGBB in list, got {part:?}")));
        };
        out.push(norm);
    }
    Ok(out)
}

/// Parses a `@meow 2.1` declarative script into canonical `theme.json` bytes
/// (ready for `anonymize_for_sharing` and `ugc_schema::validate_and_rewrite`).
pub fn parse_meow_script_to_json(raw: &str) -> Result<Vec<u8>> {
    if raw.len() > limits::MANIFEST {
        return fail(Code::TooLarge, "@meow script");
    }
    let Some(script) = extract_script_body(raw) else {
        return fail(Code::Malformed, "script must begin with @meow 2.1");
    };
    parse_script_body(script, None)
}

#[derive(Default)]
pub(crate) struct ScriptNotices {
    pub trailing_line: Option<usize>,
    pub changes: Vec<String>,
    pub contrast_repaired: bool,
}

pub(crate) fn parse_script_body(script: &str, mut notices: Option<&mut ScriptNotices>) -> Result<Vec<u8>> {
    if script.len() > limits::MANIFEST {
        return fail(Code::TooLarge, "@meow script");
    }

    let mut base = "current".to_string();
    let mut seen_header = false;
    let mut blocks: Vec<(String, Option<f64>, Vec<(usize, String)>)> = Vec::new();
    let mut current_block: Option<(String, Option<f64>, Vec<(usize, String)>, isize)> = None;

    let fold_fullwidth = notices.is_none();
    for (idx, raw_line) in script.lines().enumerate() {
        let line_no = idx + 1;
        let folded = if fold_fullwidth {
            fold_fullwidth_line(raw_line)
        } else {
            std::borrow::Cow::Borrowed(raw_line)
        };
        let line = strip_comment(&folded).trim();
        if line.is_empty() {
            continue;
        }
        if !seen_header {
            let toks: Vec<&str> = line.split_whitespace().collect();
            if toks.first().copied() != Some(MEOW_SCRIPT_HEADER) {
                return Err(dsl_err(line_no, "expected @meow header"));
            }
            let mut i = 1;
            if let Some(ver) = toks.get(1) {
                let vclean = ver.trim_start_matches('v');
                if vclean == "base" {
                    i = 1;
                } else if vclean.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
                    i = 2;
                }
            }
            while i < toks.len() {
                if toks[i] == "base" {
                    if let Some(b) = toks.get(i + 1) {
                        base = b.to_string();
                    }
                    i += 2;
                } else {
                    i += 1;
                }
            }
            seen_header = true;
            continue;
        }

        if let Some((ref bname, bop, ref mut blines, ref mut depth)) = current_block {
            let delta = brace_delta(line);
            let next_depth = *depth + delta;
            if next_depth < 0 {
                return Err(dsl_err(line_no, "unexpected '}'"));
            }
            if next_depth == 0 {
                if let Some(before_close) = line.strip_suffix('}') {
                    let inner = before_close.trim();
                    if !inner.is_empty() {
                        blines.push((line_no, inner.to_string()));
                    }
                }
                blocks.push((bname.clone(), bop, std::mem::take(blines)));
                current_block = None;
            } else {
                *depth = next_depth;
                blines.push((line_no, line.to_string()));
            }
            continue;
        }

        if let Some((head, tail)) = line.split_once('{') {
            let (name, shader_op) = parse_block_head(line_no, head)?;
            let rest = tail.trim();
            let depth_after = 1isize + brace_delta(rest);
            if depth_after < 0 {
                return Err(dsl_err(line_no, "unexpected '}'"));
            }
            if depth_after == 0 {
                let inner_trimmed = rest.strip_suffix('}').unwrap_or(rest).trim();
                let mut bl = Vec::new();
                if !inner_trimmed.is_empty() {
                    bl.push((line_no, inner_trimmed.to_string()));
                }
                blocks.push((name.to_string(), shader_op, bl));
            } else {
                let mut bl = Vec::new();
                if !rest.is_empty() {
                    bl.push((line_no, rest.to_string()));
                }
                current_block = Some((name.to_string(), shader_op, bl, depth_after));
            }
        } else {
            // Stop cleanly if trailing chat text follows the final closing brace.
            if !blocks.is_empty() {
                if let Some(notices) = &mut notices {
                    notices.trailing_line = Some(line_no);
                }
                break;
            }
            return Err(dsl_err(line_no, format!("expected block opening, got {line:?}")));
        }
    }
    if current_block.is_some() {
        return fail(Code::Malformed, "@meow: unclosed block (missing '}')");
    }
    if blocks.is_empty() {
        return fail(Code::Malformed, "@meow: no blocks found");
    }

    // Start from canonical starter defaults so omitted optional directives stay clean and deterministic.
    let mut surface = json!({"glassShape": "capsule", "glassStrength": "balanced", "material": "glass"});
    let mut pal_light: Option<Value> = None;
    let mut pal_dark: Option<Value> = None;
    let mut keycap = json!({"borderWidth": 0.5, "cornerRadius": 8.0, "opacity": 0.94, "pressStyle": "tint", "shadow": 0.35});
    let mut layers: Vec<Value> = Vec::new();
    let mut motifs: Vec<Value> = Vec::new();
    let mut rigs: Vec<Value> = Vec::new();
    let mut effects = json!({
        "keyPopups": true,
        "particles": {"dark": ["#F4A8B8", "#FFD1DC"], "density": 1.0, "kind": "none", "light": ["#E8839B", "#F7B7C4"]}
    });
    let mut layout = json!({
        "bottomOffset": 0.0,
        "bottomRow": ["symbols", "toggleLang", "space", "return"],
        "keyGap": 5.0,
        "keyHeightDelta": 0,
        "quickMarks": ["，", "。", "？", "！", "、"],
        "rowGap": 10.0,
        "sideMargin": 4.0
    });
    let mut typography = json!({
        "candidateScale": 1.0, "caseDisplay": "auto", "fontFamily": "system",
        "fontWeight": "regular", "keyScale": 1.0, "utilityScale": 1.0
    });
    let mut cat_spec: Option<Value> = None;
    // `@meow 8.0` palette detail that schema 2 cannot hold; MDL1 keeps it, the legacy JSON does not.
    let mut lowered: Vec<String> = Vec::new();

    for (bname, bop, blines) in blocks {
        match bname.as_str() {
            "surface" => parse_surface_block(&blines, &mut surface, &mut cat_spec)?,
            "palette light" => pal_light = Some(parse_palette_block(&blines, &mut lowered)?),
            "palette dark" => pal_dark = Some(parse_palette_block(&blines, &mut lowered)?),
            "palette" => {
                let parsed = parse_palette_block(&blines, &mut lowered)?;
                if pal_light.is_none() { pal_light = Some(parsed.clone()); }
                if pal_dark.is_none() { pal_dark = Some(parsed); }
            }
            "keycap" => parse_keycap_block(&blines, &mut keycap)?,
            "layers" => {
                for (ln, text) in &blines {
                    layers.push(parse_layer_line(*ln, text)?);
                }
            }
            "motifs" => {
                for (ln, text) in &blines {
                    motifs.push(parse_motif_line(*ln, text)?);
                }
            }
            "deckShader" => {
                let code = blines.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join("\n");
                surface["deckShader"] = json!({"code": code, "opacity": bop.unwrap_or(0.8)});
            }
            "capShader" => {
                let code = blines.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join("\n");
                keycap["capShader"] = json!({"code": code, "opacity": bop.unwrap_or(0.8)});
            }
            "rigs" => {
                for (ln, text) in &blines {
                    rigs.push(parse_rig_line(*ln, text)?);
                }
            }
            "stage" => {
                effects["stage"] = parse_stage_block(&blines)?;
            }
            "effects" => parse_effects_block(&blines, &mut effects, &mut cat_spec)?,
            "layout" => parse_layout_block(&blines, &mut layout)?,
            "type" => parse_type_block(&blines, &mut typography)?,
            _ => {}
        }
    }

    if !layers.is_empty() {
        surface["layers"] = Value::Array(layers);
    }
    if !motifs.is_empty() {
        surface["motifs"] = Value::Array(motifs);
    }
    if !rigs.is_empty() {
        effects["rigs"] = Value::Array(rigs);
    }
    if pal_light.is_none() && pal_dark.is_none() {
        return Err(Error::new(Code::Malformed, "@meow: missing palette block"));
    }
    let light = pal_light.clone().or_else(|| pal_dark.clone()).unwrap();
    let dark = pal_dark.or(pal_light).unwrap();

    let mut root = json!({
        "effects": effects,
        "keycap": keycap,
        "layout": layout,
        "meta": {"base": base, "id": "shared_placeholder", "name": "自訂主題", "schema": THEME_SCHEMA},
        "palette": {"dark": dark, "light": light},
        "surface": surface,
        "typography": typography,
    });
    if let Some(cs) = cat_spec {
        root["assets"] = json!({"cats": cs});
    }
    let original = notices.as_ref().map(|_| root.clone());
    crate::ugc_normalize::normalize_lenient_theme(&mut root);
    if let (Some(original), Some(notices)) = (original, notices) {
        note_changes(&original, &root, "", notices);
        notices.changes.extend(lowered);
    }
    Ok(canonical_json(&root))
}

// Compare values that were already present. Filling omitted defaults is part
// of the legacy grammar. Case and shorthand differences in hex are lossless.
fn note_changes(before: &Value, after: &Value, path: &str, notices: &mut ScriptNotices) {
    match (before, after) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, value) in a {
                let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                note_changes(value, b.get(key).unwrap_or(&Value::Null), &path, notices);
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() <= b.len() => {
            for (i, (old, new)) in a.iter().zip(b).enumerate() {
                note_changes(old, new, &format!("{path}[{i}]"), notices);
            }
        }
        (Value::String(a), Value::String(b)) if a.starts_with('#') && b.starts_with('#')
            && crate::ugc_normalize::normalize_hex_str(a) == crate::ugc_normalize::normalize_hex_str(b) => {}
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => {}
        _ if before == after => {}
        _ => {
            notices.contrast_repaired |= path.starts_with("palette.")
                && [".ink", ".pillText", ".keyText"].iter().any(|k| path.ends_with(k));
            let rewrite = if after.is_null() { format!("delete `{path}`") }
                else if after.is_array() || after.is_object() { format!("use supported values for `{path}`") }
                else { format!("write `{path}` as `{after}`") };
            notices.changes.push(rewrite);
        }
    }
}

fn split_kv(line_no: usize, line: &str) -> Result<(&str, &str)> {
    let Some((k, v)) = line.split_once(':') else {
        return Err(dsl_err(line_no, format!("expected 'key: value', got {line:?}")));
    };
    Ok((k.trim(), v.trim()))
}

fn brace_delta(s: &str) -> isize {
    let mut d = 0isize;
    for b in s.bytes() {
        if b == b'{' {
            d += 1;
        } else if b == b'}' {
            d -= 1;
        }
    }
    d
}

fn parse_block_head(line_no: usize, head: &str) -> Result<(&'static str, Option<f64>)> {
    let (name_part, op_part) = match head.split_once('@') {
        Some((n, o)) => (n.trim(), Some(o.trim())),
        None => (head.trim(), None),
    };
    let raw_name = name_part.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    let name = match raw_name.as_str() {
        "surface" => "surface",
        "palette light" | "light palette" => "palette light",
        "palette dark" | "dark palette" => "palette dark",
        "palette" => "palette",
        "keycap" | "keycaps" | "keys" => "keycap",
        "layers" | "layer" => "layers",
        "motifs" | "motif" => "motifs",
        "deckshader" | "deck shader" | "shader" => "deckShader",
        "capshader" | "cap shader" | "keycapshader" | "keyshader" => "capShader",
        "rigs" | "rig" => "rigs",
        "stage" | "arcade" | "game" | "playground" => "stage",
        "effects" | "effect" => "effects",
        "layout" => "layout",
        "type" | "typography" | "font" => "type",
        _ => return Err(dsl_err(line_no, format!("unknown block {raw_name:?}"))),
    };
    let parsed_op = match op_part.and_then(|o| o.split_whitespace().next()) {
        Some(tok) => Some(parse_pct_or_unit(tok, line_no)?),
        None => None,
    };
    Ok((name, parsed_op))
}

fn parse_surface_block(lines: &[(usize, String)], out: &mut Value, cat_spec: &mut Option<Value>) -> Result<()> {
    for &(ln, ref line) in lines {
        let (k, v) = split_kv(ln, line)?;
        let toks: Vec<&str> = v.split_whitespace().collect();
        match k {
            "material" => {
                let mat = *toks.first().ok_or_else(|| dsl_err(ln, "missing material"))?;
                out["material"] = json!(mat);
                if let Some(strength_tok) = toks.get(1) {
                    out["materialStrength"] = json!(parse_pct_or_unit(strength_tok, ln)?);
                }
            }
            "glass" => {
                if toks.len() != 2 {
                    return Err(dsl_err(ln, "glass expects '<shape> <strength>'"));
                }
                out["glassShape"] = json!(toks[0]);
                out["glassStrength"] = json!(toks[1]);
            }
            "barStyle" => {
                let bs = *toks.first().ok_or_else(|| dsl_err(ln, "missing barStyle"))?;
                out["barStyle"] = json!(bs);
            }
            "deckCorner" => {
                let dc = *toks.first().ok_or_else(|| dsl_err(ln, "missing deckCorner"))?;
                out["deckCorner"] = json!(dc);
            }
            "deckRadius" => {
                let dr = parse_f64_token(toks.first().ok_or_else(|| dsl_err(ln, "missing deckRadius"))?, ln, "pt")?;
                out["deckRadius"] = json!(dr);
            }
            "barGlass" | "barMetrics" => {
                let mut i = 0;
                while i < toks.len() {
                    match toks[i] {
                        "opacity" => {
                            if let Some(op) = toks.get(i + 1) {
                                out["barOpacity"] = json!(parse_pct_or_unit(op, ln)?);
                            }
                            i += 2;
                        }
                        "border" => {
                            if let Some(bw) = toks.get(i + 1) {
                                out["barBorderWidth"] = json!(parse_f64_token(bw, ln, "pt")?);
                            }
                            i += 2;
                        }
                        _ => { i += 1; }
                    }
                }
            }
            "circadian" => {
                let Some(&first) = toks.first() else { continue };
                if matches!(first, "off" | "false" | "none") {
                    continue;
                }
                let mut ci = Map::new();
                ci.insert("enabled".into(), json!(true));
                let mut i = if matches!(first, "on" | "true") { 1 } else { 0 };
                while i < toks.len() {
                    match toks[i] {
                        "warmth" | "shift" => {
                            if let Some(wt) = toks.get(i + 1) {
                                ci.insert("warmthShift".into(), json!(parse_pct_or_unit(wt, ln)?));
                            }
                            i += 2;
                        }
                        "dawn" => { if let Some(c) = toks.get(i + 1) { ci.insert("dawnTint".into(), json!(c)); } i += 2; }
                        "noon" | "day" => { if let Some(c) = toks.get(i + 1) { ci.insert("noonTint".into(), json!(c)); } i += 2; }
                        "dusk" | "sunset" => { if let Some(c) = toks.get(i + 1) { ci.insert("duskTint".into(), json!(c)); } i += 2; }
                        "night" | "midnight" => { if let Some(c) = toks.get(i + 1) { ci.insert("nightTint".into(), json!(c)); } i += 2; }
                        _ => { i += 1; }
                    }
                }
                out["circadian"] = Value::Object(ci);
            }
            "shader" => {
                let kind = *toks.first().ok_or_else(|| dsl_err(ln, "missing shader kind"))?;
                let mut sh = json!({"intensity": 1.0, "kind": kind, "scale": 1.0, "speed": 1.0});
                let mut i = 1;
                while i < toks.len() {
                    let t = toks[i];
                    if t == "speed" {
                        sh["speed"] = json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing shader speed"))?, ln, "x")?);
                        i += 2;
                    } else if t == "scale" {
                        sh["scale"] = json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing shader scale"))?, ln, "x")?);
                        i += 2;
                    } else if is_hex_tok(t) {
                        sh["tint"] = json!(t);
                        if toks.get(i + 1).copied() == Some("/") {
                            let dt = *toks.get(i + 2).ok_or_else(|| dsl_err(ln, "missing shader darkTint"))?;
                            sh["darkTint"] = json!(dt);
                            i += 3;
                        } else {
                            i += 1;
                        }
                    } else if let Ok(iv) = parse_f64_token(t, ln, "x") {
                        sh["intensity"] = json!(iv);
                        i += 1;
                    } else {
                        i += 1;
                    }
                }
                out["shader"] = sh;
            }
            "cats" => {
                if let Some(&seating) = toks.first() {
                    let mut cm = Map::new();
                    cm.insert("seating".into(), json!(seating));
                    if let Some(&art) = toks.get(1) {
                        cm.insert("style".into(), json!(art));
                    }
                    *cat_spec = Some(Value::Object(cm));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_palette_block(lines: &[(usize, String)], lowered: &mut Vec<String>) -> Result<Value> {
    let mut m = Map::new();
    for &(ln, ref line) in lines {
        let (k, v) = split_kv(ln, line)?;
        match k {
            "deck" => {
                let (colors_part, angle) = if let Some((c, a)) = v.split_once('@') {
                    (c.trim(), parse_f64_token(a.trim(), ln, "deg")?)
                } else {
                    (v, 180.0)
                };
                let mut deck: Vec<String> = colors_part
                    .split("->")
                    .filter_map(|p| p.split_whitespace().next())
                    .map(|p| p.trim().to_ascii_uppercase())
                    .filter(|p| !p.is_empty())
                    .collect();
                if deck.len() > 3 {
                    lowered.push(format!("line {ln}: deck {} stops -> first, middle, last", deck.len()));
                    deck = vec![deck[0].clone(), deck[deck.len() / 2].clone(), deck[deck.len() - 1].clone()];
                }
                m.insert("deck".into(), json!(deck));
                m.insert("deckAngle".into(), json!(angle));
            }
            "bar" => {
                // #BARBG [ink #INK [/ #INK2]]
                let toks: Vec<&str> = v.split_whitespace().collect();
                if let Some(bg) = toks.first() {
                    m.insert("barBg".into(), json!(bg));
                }
                if let Some(ink_pos) = toks.iter().position(|t| *t == "ink") {
                    if let Some(ink1) = toks.get(ink_pos + 1) {
                        m.insert("ink".into(), json!(ink1));
                        let ink2 = if toks.get(ink_pos + 2).copied() == Some("/") {
                            toks.get(ink_pos + 3).copied().unwrap_or(*ink1)
                        } else {
                            *ink1
                        };
                        m.insert("inkSecondary".into(), json!(ink2));
                    }
                }
            }
            "pill" => {
                // #P1 [-> #P2] [text #PT] [rim #RIM]
                let toks: Vec<&str> = v.split_whitespace().collect();
                let mut pill = Vec::new();
                let mut i = 0;
                if let Some(&first) = toks.first().filter(|t| is_hex_tok(t)) {
                    pill.push(first.to_string());
                    i = 1;
                    while toks.get(i).copied() == Some("->") {
                        if let Some(&next) = toks.get(i + 1) {
                            pill.push(next.to_string());
                            i += 2;
                        } else {
                            break;
                        }
                    }
                }
                while i < toks.len() {
                    if toks[i] == "text" {
                        if let Some(&pt) = toks.get(i + 1) {
                            m.insert("pillText".into(), json!(pt));
                        }
                        i += 2;
                    } else if toks[i] == "rim" {
                        lowered.push(format!("line {ln}: pill rim dropped"));
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                if pill.is_empty() {
                    pill = v.split("->").map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
                }
                m.insert("pill".into(), json!(pill));
            }
            "keys" => {
                // #CHAR [-> #BOT] [util #UTIL [-> #UBOT]] [text #TEXT] [border #BORDER] [accent #ACCENT [-> #ABOT]] ...
                let toks: Vec<&str> = v.split_whitespace().collect();
                if toks.contains(&"->") {
                    lowered.push(format!("line {ln}: key gradients -> their top colour"));
                }
                let mut i = 0;
                if let Some(first) = toks.first().copied().filter(|t| is_hex_tok(t)) {
                    m.insert("keyChar".into(), json!(first));
                    i = if toks.get(1).copied() == Some("->") { 3 } else { 1 };
                }
                while i < toks.len() {
                    match toks[i] {
                        "char" => {
                            if let Some(c) = toks.get(i + 1) { m.insert("keyChar".into(), json!(c)); }
                            i += if toks.get(i + 2).copied() == Some("->") { 4 } else { 2 };
                        }
                        "util" | "utility" => {
                            if let Some(c) = toks.get(i + 1) { m.insert("keyUtility".into(), json!(c)); }
                            i += if toks.get(i + 2).copied() == Some("->") { 4 } else { 2 };
                        }
                        "text" | "ink" => { if let Some(c) = toks.get(i + 1) { m.insert("keyText".into(), json!(c)); } i += 2; }
                        "border" => { if let Some(c) = toks.get(i + 1) { m.insert("keyBorder".into(), json!(c)); } i += 2; }
                        "accent" => {
                            if let Some(c) = toks.get(i + 1) { m.insert("accent".into(), json!(c)); }
                            i += if toks.get(i + 2).copied() == Some("->") { 4 } else { 2 };
                        }
                        _ => { i += 1; }
                    }
                }
            }
            "accent" => {
                if let Some(c) = v.split_whitespace().next() {
                    m.insert("accent".into(), json!(c));
                }
            }
            "wash" => lowered.push(format!("line {ln}: wash dropped")),
            _ => return Err(dsl_err(ln, format!("unknown palette directive {k:?}"))),
        }
    }
    Ok(Value::Object(m))
}

fn parse_keycap_block(lines: &[(usize, String)], out: &mut Value) -> Result<()> {
    let mut overrides = Map::new();
    let mut artisans = Map::new();
    for &(ln, ref line) in lines {
        if let Some(rest) = line.strip_prefix("artisan ") {
            let rest = rest.trim();
            let Some((target_part, body_part)) = rest.split_once('{') else {
                return Err(dsl_err(ln, "artisan expects 'artisan <target> { ... }'"));
            };
            let target = target_part.trim();
            let body = body_part.strip_suffix('}').ok_or_else(|| dsl_err(ln, "artisan missing '}'"))?.trim();
            let toks: Vec<&str> = body.split_whitespace().collect();
            let mut ar = Map::new();
            let mut i = 0;
            while i < toks.len() {
                match toks[i] {
                    "motif" => {
                        ar.insert("motif".into(), json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing artisan motif"))?));
                        i += 2;
                    }
                    "accent" | "color" => {
                        let c = *toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing artisan accent"))?;
                        ar.insert("accent".into(), json!(c));
                        if toks.get(i + 2).copied() == Some("/") {
                            if let Some(dc) = toks.get(i + 3) {
                                ar.insert("darkAccent".into(), json!(dc));
                                i += 4;
                                continue;
                            }
                        }
                        i += 2;
                    }
                    "resin" | "depth" => {
                        ar.insert("resinDepth".into(), json!(parse_pct_or_unit(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing resin"))?, ln)?));
                        i += 2;
                    }
                    _ => { i += 1; }
                }
            }
            artisans.insert(target.to_string(), Value::Object(ar));
            continue;
        }
        if let Some(rest) = line.strip_prefix("override ") {
            let rest = rest.trim();
            let Some((target_part, body_part)) = rest.split_once('{') else {
                return Err(dsl_err(ln, "override expects 'override <target> { ... }'"));
            };
            let target = target_part.trim();
            let body = body_part.strip_suffix('}').ok_or_else(|| dsl_err(ln, "override missing '}'"))?.trim();
            let toks: Vec<&str> = body.split_whitespace().collect();
            let mut ov = Map::new();
            let mut i = 0;
            while i < toks.len() {
                match toks[i] {
                    "fill" => {
                        let f1 = *toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing fill color"))?;
                        ov.insert("fill".into(), json!(f1));
                        if toks.get(i + 2).copied() == Some("->") {
                            let f2 = *toks.get(i + 3).ok_or_else(|| dsl_err(ln, "missing fill2 color"))?;
                            ov.insert("fill2".into(), json!(f2));
                            i += 4;
                        } else {
                            i += 2;
                        }
                    }
                    "fill2" => {
                        let f2 = *toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing fill2 color"))?;
                        ov.insert("fill2".into(), json!(f2));
                        i += 2;
                    }
                    "text" | "border" | "glow" => {
                        let c = *toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing override color"))?;
                        ov.insert(toks[i].into(), json!(c));
                        i += 2;
                    }
                    "r" | "radius" => {
                        let r = parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing override radius"))?, ln, "pt")?;
                        ov.insert("cornerRadius".into(), json!(r));
                        i += 2;
                    }
                    other => return Err(dsl_err(ln, format!("disallowed or unknown override property {other:?}"))),
                }
            }
            overrides.insert(target.to_string(), Value::Object(ov));
            continue;
        }
        let val = if let Some((k, v)) = line.split_once(':') {
            let k = k.trim();
            if k == "sculpt" {
                let stoks: Vec<&str> = v.trim().split_whitespace().collect();
                let mut sc = Map::new();
                let mut si = 0;
                while si < stoks.len() {
                    match stoks[si] {
                        "depth" => {
                            sc.insert("depth".into(), json!(parse_f64_token(stoks.get(si + 1).ok_or_else(|| dsl_err(ln, "missing sculpt depth"))?, ln, "pt")?));
                            si += 2;
                        }
                        "skirt" => {
                            let c = *stoks.get(si + 1).ok_or_else(|| dsl_err(ln, "missing skirt color"))?;
                            sc.insert("skirtColor".into(), json!(c));
                            if stoks.get(si + 2).copied() == Some("/") {
                                let dc = *stoks.get(si + 3).ok_or_else(|| dsl_err(ln, "missing darkSkirtColor"))?;
                                sc.insert("darkSkirtColor".into(), json!(dc));
                                si += 4;
                            } else {
                                si += 2;
                            }
                        }
                        "light" => {
                            sc.insert("lightAngle".into(), json!(parse_f64_token(stoks.get(si + 1).ok_or_else(|| dsl_err(ln, "missing light angle"))?, ln, "deg")?));
                            si += 2;
                        }
                        "legend" => {
                            sc.insert("legendStyle".into(), json!(*stoks.get(si + 1).ok_or_else(|| dsl_err(ln, "missing legendStyle"))?));
                            si += 2;
                        }
                        "ornament" => {
                            sc.insert("ornament".into(), json!(*stoks.get(si + 1).ok_or_else(|| dsl_err(ln, "missing ornament"))?));
                            si += 2;
                        }
                        "subsurface" => {
                            sc.insert("subsurface".into(), json!(parse_pct_or_unit(stoks.get(si + 1).ok_or_else(|| dsl_err(ln, "missing subsurface"))?, ln)?));
                            si += 2;
                        }
                        _ => {
                            si += 1;
                        }
                    }
                }
                if !sc.is_empty() {
                    out["sculpt"] = Value::Object(sc);
                }
                continue;
            }
            if k == "spatial" {
                out["spatial"] = parse_spatial_directive(ln, v.trim())?;
                continue;
            }
            if k == "popup" {
                let ptoks: Vec<&str> = v.trim().split_whitespace().collect();
                let mut pp = Map::new();
                let mut pi = 0;
                while pi < ptoks.len() {
                    match ptoks[pi] {
                        "teardrop" | "rounded" | "pill" | "pixel" => {
                            pp.insert("shape".into(), json!(ptoks[pi]));
                            pi += 1;
                        }
                        "shape" => {
                            if let Some(sh) = ptoks.get(pi + 1) { pp.insert("shape".into(), json!(sh)); }
                            pi += 2;
                        }
                        "fill" => {
                            if let Some(c) = ptoks.get(pi + 1) {
                                pp.insert("fill".into(), json!(c));
                                if ptoks.get(pi + 2).copied() == Some("/") {
                                    if let Some(dc) = ptoks.get(pi + 3) { pp.insert("darkFill".into(), json!(dc)); }
                                    pi += 4;
                                    continue;
                                }
                            }
                            pi += 2;
                        }
                        "text" => {
                            if let Some(c) = ptoks.get(pi + 1) {
                                pp.insert("text".into(), json!(c));
                                if ptoks.get(pi + 2).copied() == Some("/") {
                                    if let Some(dc) = ptoks.get(pi + 3) { pp.insert("darkText".into(), json!(dc)); }
                                    pi += 4;
                                    continue;
                                }
                            }
                            pi += 2;
                        }
                        "border" => {
                            if let Some(c) = ptoks.get(pi + 1) { pp.insert("border".into(), json!(c)); }
                            pi += 2;
                        }
                        "scale" => {
                            if let Some(sc) = ptoks.get(pi + 1) { pp.insert("scale".into(), json!(parse_pct_or_unit(sc, ln)?)); }
                            pi += 2;
                        }
                        _ => { pi += 1; }
                    }
                }
                if !pp.is_empty() {
                    out["popup"] = Value::Object(pp);
                }
                continue;
            }
            if k != "style" {
                continue;
            }
            v.trim()
        } else {
            line.as_str()
        };
        let toks: Vec<&str> = val.split_whitespace().collect();
        let mut i = 0;
        while i < toks.len() {
            match toks[i] {
                "shape" => {
                    out["shape"] = json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing shape"))?);
                    i += 2;
                }
                "rim" => {
                    out["rim"] = json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing rim"))?);
                    i += 2;
                }
                "profile" => {
                    out["profile"] = json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing profile"))?);
                    i += 2;
                }
                "r" | "radius" => {
                    let r = parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing corner radius"))?, ln, "pt")?;
                    out["cornerRadius"] = json!(r);
                    i += 2;
                }
                "opacity" => {
                    let op = parse_pct_or_unit(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing opacity"))?, ln)?;
                    out["opacity"] = json!(op);
                    i += 2;
                }
                "shadow" => {
                    let sh = parse_pct_or_unit(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing shadow"))?, ln)?;
                    out["shadow"] = json!(sh);
                    i += 2;
                }
                "border" => {
                    let bw = parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing border width"))?, ln, "pt")?;
                    out["borderWidth"] = json!(bw);
                    i += 2;
                }
                "press" => {
                    out["pressStyle"] = json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing press style"))?);
                    i += 2;
                }
                _ => {
                    i += 1;
                }
            }
        }
    }
    if !overrides.is_empty() {
        out["overrides"] = Value::Object(overrides);
    }
    if !artisans.is_empty() {
        out["artisan"] = Value::Object(artisans);
    }
    Ok(())
}

fn tokenize_keeping_brackets(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'[' {
            let start = i;
            while i < bytes.len() && bytes[i] != b']' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            out.push(&s[start..i]);
        } else {
            let start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            out.push(&s[start..i]);
        }
    }
    out
}

fn parse_spatial_directive(ln: usize, raw: &str) -> Result<Value> {
    let toks = tokenize_keeping_brackets(raw);
    let mut sp = Map::new();
    let mut i = 0;
    while i < toks.len() {
        match toks[i] {
            "gradient" => {
                let mode = *toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing gradient mode"))?;
                sp.insert("gradientMode".into(), json!(mode));
                i += 2;
                if let Some(&b1) = toks.get(i).filter(|t| t.starts_with('[')) {
                    sp.insert("gradientColors".into(), json!(parse_hex_list(b1, ln)?));
                    i += 1;
                    if toks.get(i).copied() == Some("/") {
                        if let Some(&b2) = toks.get(i + 1).filter(|t| t.starts_with('[')) {
                            sp.insert("darkGradientColors".into(), json!(parse_hex_list(b2, ln)?));
                            i += 2;
                        }
                    }
                }
                if let Some(&st_tok) = toks.get(i) {
                    if st_tok.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
                        sp.insert("gradientStrength".into(), json!(parse_pct_or_unit(st_tok, ln)?));
                        i += 1;
                    }
                }
            }
            "zone" => {
                let rule = *toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing zone rule"))?;
                sp.insert("zoneRule".into(), json!(rule));
                i += 2;
                if let Some(&zf) = toks.get(i).filter(|t| is_hex_tok(t)) {
                    sp.insert("zoneFill".into(), json!(zf));
                    i += 1;
                    if toks.get(i).copied() == Some("/") {
                        if let Some(&dzf) = toks.get(i + 1).filter(|t| is_hex_tok(t)) {
                            sp.insert("darkZoneFill".into(), json!(dzf));
                            i += 2;
                        }
                    }
                }
            }
            "jitter" => {
                sp.insert("jitterAngle".into(), json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing jitterAngle"))?, ln, "deg")?));
                i += 2;
            }
            "r" | "radius" | "jitterRadius" => {
                sp.insert("jitterRadius".into(), json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing jitterRadius"))?, ln, "pt")?));
                i += 2;
            }
            "hand" | "handDrawn" => {
                sp.insert("handDrawn".into(), json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing handDrawn style"))?));
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }
    Ok(Value::Object(sp))
}

fn parse_motif_line(ln: usize, line: &str) -> Result<Value> {
    let (body, opacity) = if let Some((b, op_str)) = line.rsplit_once('@') {
        let op = op_str.split_whitespace().next().map(|t| parse_pct_or_unit(t, ln)).transpose()?.unwrap_or(0.35);
        (b, op)
    } else {
        (line, 0.35)
    };
    let toks: Vec<&str> = body.split_whitespace().collect();
    if toks.is_empty() {
        return Err(dsl_err(ln, "incomplete motif directive"));
    }
    let kind = toks[0];
    let (color, dark_color, param_end) = if toks.len() >= 4
        && toks[toks.len() - 2] == "/"
        && is_hex_tok(toks[toks.len() - 1])
        && is_hex_tok(toks[toks.len() - 3])
    {
        (toks[toks.len() - 3].to_string(), Some(toks[toks.len() - 1].to_string()), toks.len() - 3)
    } else if toks.len() >= 2 && is_hex_tok(toks[toks.len() - 1]) {
        (toks[toks.len() - 1].to_string(), None, toks.len() - 1)
    } else {
        ("#8E9AAF".to_string(), None, toks.len())
    };

    let mut x = 0.5;
    let mut y = 0.5;
    let mut scale = 1.0;
    let mut rotation = 0.0;
    let params = &toks[1..param_end];
    let mut i = 0;
    while i < params.len() {
        match params[i] {
            "at" => {
                x = parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing motif x"))?, ln)?;
                y = parse_pct_or_unit(params.get(i + 2).ok_or_else(|| dsl_err(ln, "missing motif y"))?, ln)?;
                i += 3;
            }
            "scale" => {
                scale = parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing motif scale"))?, ln, "x")?;
                i += 2;
            }
            "rot" | "rotation" | "angle" => {
                rotation = parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing motif rotation"))?, ln, "deg")?;
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }
    let mut node = json!({
        "color": color,
        "kind": kind,
        "opacity": opacity,
        "rotation": rotation,
        "scale": scale,
        "x": x,
        "y": y,
    });
    if let Some(dc) = dark_color {
        node["darkColor"] = json!(dc);
    }
    Ok(node)
}

fn parse_layer_line(ln: usize, line: &str) -> Result<Value> {
    let (body, opacity, trailing_anim) = if let Some((b, op_str)) = line.rsplit_once('@') {
        let op_toks: Vec<&str> = op_str.split_whitespace().collect();
        let op = match op_toks.first() {
            Some(t) => parse_pct_or_unit(t, ln)?,
            None => 0.25,
        };
        let ta = if op_toks.len() >= 3 && op_toks[1] == "anim" { Some(op_toks[2]) } else { None };
        (b, op, ta)
    } else {
        (line, 0.25, None)
    };
    let toks: Vec<&str> = body.split_whitespace().collect();
    if toks.is_empty() {
        return Err(dsl_err(ln, "incomplete layer directive"));
    }
    let kind = toks[0];

    // Extract trailing `#LIGHT` or `#LIGHT / #DARK` colors from the end of `toks` (default `#FFFFFF` if omitted).
    let (color, dark_color, param_end) = if toks.len() >= 4 && toks[toks.len() - 2] == "/" && is_hex_tok(toks[toks.len() - 1]) && is_hex_tok(toks[toks.len() - 3]) {
        (toks[toks.len() - 3].to_string(), Some(toks[toks.len() - 1].to_string()), toks.len() - 3)
    } else if toks.len() >= 2 && is_hex_tok(toks[toks.len() - 1]) {
        (toks[toks.len() - 1].to_string(), None, toks.len() - 1)
    } else {
        ("#FFFFFF".to_string(), None, toks.len())
    };

    let mut m = Map::new();
    m.insert("kind".into(), json!(kind));
    m.insert("color".into(), json!(color));
    if let Some(dc) = dark_color {
        m.insert("darkColor".into(), json!(dc));
    }
    m.insert("opacity".into(), json!(opacity));
    if let Some(a) = trailing_anim {
        m.insert("anim".into(), json!(a));
    }

    let params = &toks[1..param_end];
    let mut i = 0;
    while i < params.len() {
        if params[i] == "anim" {
            m.insert("anim".into(), json!(*params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing anim"))?));
            i += 2;
            continue;
        }
        let is_dots = matches!(kind, "dots" | "polka" | "halftone");
        match params[i] {
            "at" => {
                let x = parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing x"))?, ln)?;
                let y = parse_pct_or_unit(params.get(i + 2).ok_or_else(|| dsl_err(ln, "missing y"))?, ln)?;
                m.insert("x".into(), json!(x));
                m.insert("y".into(), json!(y));
                i += 3;
            }
            "size" => {
                let w = parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing w"))?, ln)?;
                let h = parse_pct_or_unit(params.get(i + 2).ok_or_else(|| dsl_err(ln, "missing h"))?, ln)?;
                m.insert("w".into(), json!(w));
                m.insert("h".into(), json!(h));
                i += 3;
            }
            "r" | "radius" => {
                let tok = params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing radius"))?;
                if is_dots {
                    m.insert("dotRadius".into(), json!(parse_f64_token(tok, ln, "pt")?));
                } else {
                    m.insert("radius".into(), json!(parse_pct_or_unit(tok, ln)?));
                }
                i += 2;
            }
            "stroke" => {
                let sw = parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing strokeWidth"))?, ln, "pt")?;
                m.insert("strokeWidth".into(), json!(sw));
                i += 2;
            }
            "from" => {
                let x1 = parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing x1"))?, ln)?;
                let y1 = parse_pct_or_unit(params.get(i + 2).ok_or_else(|| dsl_err(ln, "missing y1"))?, ln)?;
                m.insert("x1".into(), json!(x1));
                m.insert("y1".into(), json!(y1));
                i += 3;
            }
            "to" => {
                let x2 = parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing x2"))?, ln)?;
                let y2 = parse_pct_or_unit(params.get(i + 2).ok_or_else(|| dsl_err(ln, "missing y2"))?, ln)?;
                m.insert("x2".into(), json!(x2));
                m.insert("y2".into(), json!(y2));
                i += 3;
            }
            "y" => {
                m.insert("y".into(), json!(parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing y"))?, ln)?));
                i += 2;
            }
            "amp" | "amplitude" => {
                m.insert("amplitude".into(), json!(parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing amp"))?, ln)?));
                i += 2;
            }
            "freq" | "frequency" => {
                m.insert("frequency".into(), json!(parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing freq"))?, ln, "x")?));
                i += 2;
            }
            "phase" => {
                m.insert("phase".into(), json!(parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing phase"))?, ln, "rad")?));
                i += 2;
            }
            "spacing" => {
                m.insert("spacing".into(), json!(parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing spacing"))?, ln)?));
                i += 2;
            }
            "count" => {
                m.insert("count".into(), json!(parse_i64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing count"))?, ln, "")?));
                i += 2;
            }
            "seed" => {
                m.insert("seed".into(), json!(parse_i64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing seed"))?, ln, "")?));
                i += 2;
            }
            "speed" => {
                m.insert("speed".into(), json!(parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing speed"))?, ln, "x")?));
                i += 2;
            }
            "angle" => {
                m.insert("angle".into(), json!(parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing angle"))?, ln, "deg")?));
                i += 2;
            }
            "width" => {
                m.insert("width".into(), json!(parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing width"))?, ln)?));
                i += 2;
            }
            "vertical" | "horizontal" => {
                m.insert("orientation".into(), json!(params[i]));
                i += 1;
            }
            "metallic" => {
                m.insert("metallic".into(), json!(true));
                i += 1;
            }
            "flat" => {
                m.insert("metallic".into(), json!(false));
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    Ok(Value::Object(m))
}

fn parse_rig_line(ln: usize, line: &str) -> Result<Value> {
    let (body, opacity) = if let Some((b, op_str)) = line.rsplit_once('@') {
        let op = op_str.split_whitespace().next().map(|t| parse_pct_or_unit(t, ln)).transpose()?.unwrap_or(0.45);
        (b, op)
    } else {
        (line, 0.45)
    };
    let toks: Vec<&str> = body.split_whitespace().collect();
    if toks.is_empty() {
        return Err(dsl_err(ln, "incomplete rig directive"));
    }
    let kind = toks[0];
    let (color, dark_color, param_end) = if toks.len() >= 4
        && toks[toks.len() - 2] == "/"
        && is_hex_tok(toks[toks.len() - 1])
        && is_hex_tok(toks[toks.len() - 3])
    {
        (toks[toks.len() - 3].to_string(), Some(toks[toks.len() - 1].to_string()), toks.len() - 3)
    } else if toks.len() >= 2 && is_hex_tok(toks[toks.len() - 1]) {
        (toks[toks.len() - 1].to_string(), None, toks.len() - 1)
    } else {
        ("#C9A96E".to_string(), None, toks.len())
    };

    let mut bind: Option<&str> = None;
    let mut x = 0.5;
    let mut y = 0.5;
    let mut scale = 1.0;
    let mut gain = 1.0;
    let params = &toks[1..param_end];
    let mut i = 0;
    while i < params.len() {
        match params[i] {
            "bind" => {
                bind = Some(*params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing rig bind"))?);
                i += 2;
            }
            "at" => {
                x = parse_pct_or_unit(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing rig x"))?, ln)?;
                y = parse_pct_or_unit(params.get(i + 2).ok_or_else(|| dsl_err(ln, "missing rig y"))?, ln)?;
                i += 3;
            }
            "scale" => {
                scale = parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing rig scale"))?, ln, "x")?;
                i += 2;
            }
            "gain" => {
                gain = parse_f64_token(params.get(i + 1).ok_or_else(|| dsl_err(ln, "missing rig gain"))?, ln, "x")?;
                i += 2;
            }
            _ => { i += 1; }
        }
    }
    let bind = bind.unwrap_or("tapCount");
    let mut node = json!({
        "bind": bind,
        "color": color,
        "gain": gain,
        "kind": kind,
        "opacity": opacity,
        "scale": scale,
        "x": x,
        "y": y,
    });
    if let Some(dc) = dark_color {
        node["darkColor"] = json!(dc);
    }
    Ok(node)
}

fn parse_stage_block(lines: &[(usize, String)]) -> Result<Value> {
    let mut st = Map::new();
    st.insert("mechanic".into(), json!("flappy"));
    let mut rules = Map::new();
    for &(ln, ref line) in lines {
        let (k, v) = split_kv(ln, line)?;
        match k {
            "mechanic" | "game" | "mode" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                if let Some(&m) = toks.first() {
                    st.insert("mechanic".into(), json!(m));
                }
                let mut i = 1;
                while i < toks.len() {
                    match toks[i] {
                        "hero" | "player" => {
                            if let Some(h) = toks.get(i + 1) { st.insert("heroSprite".into(), json!(h)); }
                            i += 2;
                        }
                        "obstacle" | "enemy" | "item" => {
                            if let Some(o) = toks.get(i + 1) { st.insert("obstacleSprite".into(), json!(o)); }
                            i += 2;
                        }
                        "score" => {
                            if let Some(sc) = toks.get(i + 1) {
                                st.insert("showScore".into(), json!(!matches!(*sc, "off" | "false")));
                            }
                            i += 2;
                        }
                        _ => { i += 1; }
                    }
                }
            }
            "physics" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let mut i = 0;
                while i < toks.len() {
                    match toks[i] {
                        "gravity" | "g" => {
                            if let Some(g) = toks.get(i + 1) { st.insert("gravity".into(), json!(parse_f64_token(g, ln, "x")?)); }
                            i += 2;
                        }
                        "jump" | "flap" => {
                            if let Some(j) = toks.get(i + 1) { st.insert("jumpStrength".into(), json!(parse_f64_token(j, ln, "x")?)); }
                            i += 2;
                        }
                        "speed" => {
                            if let Some(s) = toks.get(i + 1) { st.insert("speed".into(), json!(parse_f64_token(s, ln, "x")?)); }
                            i += 2;
                        }
                        "gap" => {
                            if let Some(gp) = toks.get(i + 1) { st.insert("gapSize".into(), json!(parse_pct_or_unit(gp, ln)?)); }
                            i += 2;
                        }
                        "spawn" | "rate" => {
                            if let Some(sp) = toks.get(i + 1) { st.insert("spawnRate".into(), json!(parse_f64_token(sp, ln, "x")?)); }
                            i += 2;
                        }
                        _ => { i += 1; }
                    }
                }
            }
            "colors" | "palette" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let mut i = 0;
                while i < toks.len() {
                    match toks[i] {
                        "sky" | "bg" => {
                            if let Some(c) = toks.get(i + 1) {
                                st.insert("bgTint".into(), json!(c));
                                if toks.get(i + 2).copied() == Some("/") {
                                    if let Some(dc) = toks.get(i + 3) { st.insert("darkBgTint".into(), json!(dc)); }
                                    i += 4;
                                    continue;
                                }
                            }
                            i += 2;
                        }
                        "accent" | "hero" => {
                            if let Some(c) = toks.get(i + 1) {
                                st.insert("accent".into(), json!(c));
                                if toks.get(i + 2).copied() == Some("/") {
                                    if let Some(dc) = toks.get(i + 3) { st.insert("darkAccent".into(), json!(dc)); }
                                    i += 4;
                                    continue;
                                }
                            }
                            i += 2;
                        }
                        "hazard" | "pipe" | "obstacle" => {
                            if let Some(c) = toks.get(i + 1) {
                                st.insert("hazardColor".into(), json!(c));
                                if toks.get(i + 2).copied() == Some("/") {
                                    if let Some(dc) = toks.get(i + 3) { st.insert("darkHazardColor".into(), json!(dc)); }
                                    i += 4;
                                    continue;
                                }
                            }
                            i += 2;
                        }
                        _ => { i += 1; }
                    }
                }
            }
            "init" | "tick" | "act" | "left" | "right" | "hit" | "goal" => {
                if !v.is_empty() {
                    rules.insert(k.into(), json!(v));
                }
            }
            _ => {}
        }
    }
    if !rules.is_empty() {
        st.insert("rules".into(), Value::Object(rules));
    }
    Ok(Value::Object(st))
}

fn parse_effects_block(lines: &[(usize, String)], out: &mut Value, cat_spec: &mut Option<Value>) -> Result<()> {
    for &(ln, ref line) in lines {
        let (k, v) = split_kv(ln, line)?;
        match k {
            "popups" => {
                let on = match v {
                    "on" | "true" => true,
                    "off" | "false" => false,
                    _ => return Err(dsl_err(ln, "popups expects 'on' or 'off'")),
                };
                out["keyPopups"] = json!(on);
            }
            "press" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let Some(&kind) = toks.first() else { continue };
                if matches!(kind, "none" | "off") && toks.len() == 1 {
                    continue;
                }
                let mut pe = json!({"durationMs": 260, "intensity": 1.0, "kind": kind});
                let mut i = 1;
                while i < toks.len() {
                    let t = toks[i];
                    if is_hex_tok(t) {
                        pe["color"] = json!(t);
                        if toks.get(i + 1).copied() == Some("/") {
                            if let Some(dc) = toks.get(i + 2).copied().filter(|c| is_hex_tok(c)) {
                                pe["darkColor"] = json!(dc);
                                i += 3;
                                continue;
                            }
                        }
                    } else if t.ends_with("ms") || (t.ends_with('s') && !t.ends_with("ms")) {
                        pe["durationMs"] = json!(parse_i64_token(t, ln, "ms")?);
                    } else if t.ends_with('x') || t.ends_with('%') {
                        pe["intensity"] = json!(if t.ends_with('%') { parse_pct_or_unit(t, ln)? } else { parse_f64_token(t, ln, "x")? });
                    }
                    i += 1;
                }
                out["pressEffect"] = pe;
            }
            "particles" => {
                let trimmed_v = v.trim();
                if matches!(trimmed_v, "none" | "off") {
                    out["particles"]["kind"] = json!("none");
                    continue;
                }
                if let Some(br_pos) = trimmed_v.find('[') {
                    let head: Vec<&str> = trimmed_v[..br_pos].split_whitespace().collect();
                    if let Some(&kind) = head.first() {
                        out["particles"]["kind"] = json!(kind);
                    }
                    if let Some(dens) = head.get(1) {
                        out["particles"]["density"] = json!(parse_f64_token(dens, ln, "x")?);
                    }
                    let lists = &trimmed_v[br_pos..];
                    let (l_part, d_part) = lists.split_once('/').unwrap_or((lists, lists));
                    if let Ok(light) = parse_hex_list(l_part, ln) { out["particles"]["light"] = json!(light); }
                    if let Ok(dark) = parse_hex_list(d_part, ln) { out["particles"]["dark"] = json!(dark); }
                } else {
                    let toks: Vec<&str> = trimmed_v.split_whitespace().collect();
                    if let Some(&kind) = toks.first() {
                        out["particles"]["kind"] = json!(kind);
                    }
                    let mut hexes = Vec::new();
                    for &t in &toks[1..] {
                        if is_hex_tok(t) {
                            hexes.push(t.to_string());
                        } else if let Ok(d) = parse_f64_token(t, ln, "x") {
                            out["particles"]["density"] = json!(d);
                        }
                    }
                    if !hexes.is_empty() {
                        out["particles"]["light"] = json!(hexes.clone());
                        out["particles"]["dark"] = json!(hexes);
                    }
                }
            }
            "keyLight" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let Some(&kind) = toks.first() else { continue };
                if matches!(kind, "none" | "off") && toks.len() == 1 {
                    continue;
                }
                let mut kl = json!({"decayMs": 420, "intensity": 1.0, "kind": kind});
                let mut i = 1;
                while i < toks.len() {
                    let t = toks[i];
                    if is_hex_tok(t) {
                        kl["color"] = json!(t);
                        if toks.get(i + 1).copied() == Some("/") {
                            if let Some(dc) = toks.get(i + 2).copied().filter(|c| is_hex_tok(c)) {
                                kl["darkColor"] = json!(dc);
                                i += 3;
                                continue;
                            }
                        }
                    } else if t.ends_with("ms") || (t.ends_with('s') && !t.ends_with("ms")) {
                        kl["decayMs"] = json!(parse_i64_token(t, ln, "ms")?);
                    } else if t.ends_with('x') || t.ends_with('%') {
                        kl["intensity"] = json!(if t.ends_with('%') { parse_pct_or_unit(t, ln)? } else { parse_f64_token(t, ln, "x")? });
                    }
                    i += 1;
                }
                out["keyLight"] = kl;
            }
            "triggers" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let mut tr = Map::new();
                let mut i = 0;
                while i < toks.len() {
                    match toks[i] {
                        "return" => {
                            tr.insert("onReturn".into(), json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing return trigger"))?));
                            i += 2;
                        }
                        "space" => {
                            tr.insert("onSpace".into(), json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing space trigger"))?));
                            i += 2;
                        }
                        _ => {
                            i += 1;
                        }
                    }
                }
                if !tr.is_empty() {
                    out["triggers"] = Value::Object(tr);
                }
            }
            "sound" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let profile = *toks.first().ok_or_else(|| dsl_err(ln, "missing sound profile"))?;
                let mut sd = json!({"pitch": 1.0, "profile": profile, "returnBell": "off", "volume": 0.8});
                let mut i = 1;
                while i < toks.len() {
                    match toks[i] {
                        "pitch" => {
                            sd["pitch"] = json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing pitch"))?, ln, "x")?);
                            i += 2;
                        }
                        "vol" | "volume" => {
                            sd["volume"] = json!(parse_pct_or_unit(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing volume"))?, ln)?);
                            i += 2;
                        }
                        "bell" => {
                            sd["returnBell"] = json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing bell"))?);
                            i += 2;
                        }
                        "scale" | "scaleMode" => {
                            sd["scaleMode"] = json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing scaleMode"))?);
                            i += 2;
                        }
                        "attack" => {
                            sd["attack"] = json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing sound attack"))?);
                            i += 2;
                        }
                        "body" | "resonance" => {
                            sd["resonance"] = json!(*toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing sound resonance"))?);
                            i += 2;
                        }
                        _ => {
                            i += 1;
                        }
                    }
                }
                out["sound"] = sd;
            }
            "kinematics" | "spring" | "physics" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let mut kin = Map::new();
                let mut i = 0;
                while i < toks.len() {
                    match toks[i] {
                        "stiffness" | "k" => {
                            kin.insert("stiffness".into(), json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing stiffness"))?, ln, "")?));
                            i += 2;
                        }
                        "damping" | "zeta" => {
                            kin.insert("damping".into(), json!(parse_pct_or_unit(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing damping"))?, ln)?));
                            i += 2;
                        }
                        "sink" | "sinkDepth" | "travel" => {
                            kin.insert("sinkDepth".into(), json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing sinkDepth"))?, ln, "pt")?));
                            i += 2;
                        }
                        "ripple" | "neighborRipple" | "coupled" => {
                            kin.insert("neighborRipple".into(), json!(parse_pct_or_unit(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing neighborRipple"))?, ln)?));
                            i += 2;
                        }
                        "tilt" | "edgeTilt" => {
                            kin.insert("edgeTilt".into(), json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing edgeTilt"))?, ln, "deg")?));
                            i += 2;
                        }
                        _ => { i += 1; }
                    }
                }
                if !kin.is_empty() {
                    out["kinematics"] = Value::Object(kin);
                }
            }
            "scene" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let kind = *toks.first().ok_or_else(|| dsl_err(ln, "missing scene kind"))?;
                let mut sc = json!({"intensity": 1.0, "kind": kind, "reactivity": 1.0});
                let mut i = 1;
                while i < toks.len() {
                    let t = toks[i];
                    if t == "react" || t == "reactivity" {
                        sc["reactivity"] = json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing scene reactivity"))?, ln, "x")?);
                        i += 2;
                    } else if is_hex_tok(t) {
                        sc["color"] = json!(t);
                        if toks.get(i + 1).copied() == Some("/") {
                            let dc = *toks.get(i + 2).ok_or_else(|| dsl_err(ln, "missing scene darkColor"))?;
                            sc["darkColor"] = json!(dc);
                            i += 3;
                        } else {
                            i += 1;
                        }
                    } else if let Ok(iv) = parse_f64_token(t, ln, "x") {
                        sc["intensity"] = json!(iv);
                        i += 1;
                    } else {
                        i += 1;
                    }
                }
                out["scene"] = sc;
            }
            "cats" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                let mut cm = Map::new();
                cm.insert("seating".into(), json!(toks.first().copied().unwrap_or("perched")));
                let mut i = 1;
                while i < toks.len() {
                    match toks[i] {
                        "style" => {
                            if let Some(st) = toks.get(i + 1) { cm.insert("style".into(), json!(st)); }
                            i += 2;
                        }
                        "scale" => {
                            if let Some(sc) = toks.get(i + 1) { cm.insert("scale".into(), json!(parse_pct_or_unit(sc, ln)?)); }
                            i += 2;
                        }
                        "offset" | "offsetX" => {
                            if let Some(ox) = toks.get(i + 1) { cm.insert("offsetX".into(), json!(parse_pct_or_unit(ox, ln)?)); }
                            i += 2;
                        }
                        _ => { i += 1; }
                    }
                }
                *cat_spec = Some(Value::Object(cm));
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_layout_block(lines: &[(usize, String)], out: &mut Value) -> Result<()> {
    // `for <form> { … }` scopes hold layout-spec rules (LayoutSpec) that theme.json has no
    // field for; only the top-level legacy lines map onto it.
    let mut scope_depth = 0isize;
    for &(ln, ref line) in lines {
        let depth_before = scope_depth;
        scope_depth = (scope_depth + brace_delta(line)).max(0);
        if depth_before > 0 || scope_depth > 0 {
            continue;
        }
        let (k, v) = split_kv(ln, line)?;
        match k {
            "deckMode" | "mode" => {
                let toks: Vec<&str> = v.split_whitespace().collect();
                if let Some(&dm) = toks.first() {
                    out["deckMode"] = json!(dm);
                }
                let mut i = 1;
                while i < toks.len() {
                    if toks[i] == "stage" || toks[i] == "ratio" {
                        if let Some(sr) = toks.get(i + 1) {
                            out["stageRatio"] = json!(parse_pct_or_unit(sr, ln)?);
                        }
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            "metrics" => {
                // height +2pt gap 4pt / 7pt margin 5pt bottom 4pt
                let toks: Vec<&str> = v.split_whitespace().collect();
                let mut i = 0;
                while i < toks.len() {
                    match toks[i] {
                        "height" => {
                            out["keyHeightDelta"] = json!(parse_i64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing height"))?, ln, "pt")?);
                            i += 2;
                        }
                        "gap" => {
                            let next = *toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing gap"))?;
                            if let Some((kg, rg)) = next.split_once('/') {
                                out["keyGap"] = json!(parse_f64_token(kg, ln, "pt")?);
                                out["rowGap"] = json!(parse_f64_token(rg, ln, "pt")?);
                                i += 2;
                            } else {
                                out["keyGap"] = json!(parse_f64_token(next, ln, "pt")?);
                                if toks.get(i + 2).copied() == Some("/") {
                                    if let Some(rg_tok) = toks.get(i + 3) {
                                        out["rowGap"] = json!(parse_f64_token(rg_tok, ln, "pt")?);
                                        i += 4;
                                        continue;
                                    }
                                }
                                i += 2;
                            }
                        }
                        "margin" => {
                            out["sideMargin"] = json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing margin"))?, ln, "pt")?);
                            i += 2;
                        }
                        "bottom" => {
                            out["bottomOffset"] = json!(parse_f64_token(toks.get(i + 1).ok_or_else(|| dsl_err(ln, "missing bottom"))?, ln, "pt")?);
                            i += 2;
                        }
                        _ => {
                            i += 1;
                        }
                    }
                }
            }
            "row" => {
                let slots: Vec<&str> = v.split_whitespace().collect();
                out["bottomRow"] = json!(slots);
            }
            "marks" => {
                let marks: Vec<&str> = v.split_whitespace().collect();
                out["quickMarks"] = json!(marks);
            }
            _ => {}
        }
    }
    Ok(())
}

fn apply_scale_tokens(toks: &[&str], ln: usize, out: &mut Value) -> Result<()> {
    let nums: Vec<f64> = toks
        .iter()
        .copied()
        .filter(|t| *t != "/" && *t != "scale")
        .filter_map(|t| parse_pct_or_unit(t, ln).ok())
        .collect();
    if let Some(&k) = nums.first() { out["keyScale"] = json!(k); }
    if let Some(&u) = nums.get(1) { out["utilityScale"] = json!(u); }
    if let Some(&c) = nums.get(2) { out["candidateScale"] = json!(c); }
    Ok(())
}

fn parse_type_block(lines: &[(usize, String)], out: &mut Value) -> Result<()> {
    for &(ln, ref line) in lines {
        let (k, v) = split_kv(ln, line)?;
        match k {
            "family" | "fontFamily" => out["fontFamily"] = json!(v),
            "weight" | "fontWeight" => out["fontWeight"] = json!(v),
            "case" | "caseDisplay" => out["caseDisplay"] = json!(v),
            "scale" => {
                let normalized = v.replace('/', " / ");
                let toks: Vec<&str> = normalized.split_whitespace().collect();
                apply_scale_tokens(&toks, ln, out)?;
            }
            "font" => {
                let normalized = v.replace('/', " / ");
                let toks: Vec<&str> = normalized.split_whitespace().collect();
                let scale_pos = toks.iter().position(|t| *t == "scale" || t.ends_with('%') || t.bytes().next().is_some_and(|b| b.is_ascii_digit()));
                let head = &toks[..scale_pos.unwrap_or(toks.len())];
                if let Some(&f) = head.first() { out["fontFamily"] = json!(f); }
                if let Some(&w) = head.get(1) { out["fontWeight"] = json!(w); }
                if let Some(&c) = head.get(2) { out["caseDisplay"] = json!(c); }
                if let Some(sp) = scale_pos {
                    apply_scale_tokens(&toks[sp..], ln, out)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}
