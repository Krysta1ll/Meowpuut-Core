//! `theme.json` (schema 2, the `@meow <=6.0` install format) to Mew `@meow 8.0` source: the adapter M1 migrates
//! installed themes with before X retires the JSON path (PLAN §1).
//!
//! Every drawn line is written from the JSON field by field, so each value reaches the builder as the `f32` the
//! JSON path read (`ThemeModel::from_theme_json`). Where the Mew path draws a field the JSON path ignored, or draws
//! it another way, the field is a [`DiffKind::Redrawn`] entry; where Mew has no construct for it, a
//! [`DiffKind::NotCarried`] entry. The corpus test removes every listed path from the JSON and requires the two
//! paths to build the same bytes, so the list is the whole difference.

use serde::Serialize;
use serde_json::{Map, Value};

use meowpuut_script::theme_keys::{self, Legacy};

use crate::legacy_shader::{self, Point};

/// One `@meow 8.0 for keyboard.theme` source and how it differs from the JSON path.
#[derive(Debug, Serialize)]
pub struct Migration {
    pub source: String,
    pub diffs: Vec<Diff>,
    /// What the theme uses that is not source: binary assets by the names the install record holds, with the
    /// parameters that go with them. Each has a [`DiffKind::Beside`] entry.
    pub assets: Vec<AssetUse>,
}

/// An asset of the install record that the THM compile takes beside the Mew source.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum AssetUse {
    /// `assets.font`: the font file the keyboard's legends and candidates are set in (`ThmFont`).
    Font { file: String },
    /// `assets.keycapSkin`: the 9-slice key image.
    KeycapSkin { image: String, inset: f64 },
    /// `assets.spaceMark` / `leftEnd` / `rightEnd`: an image of `size` points the surface block places (C7a).
    SurfaceImage { slot: String, image: String, size: [f64; 2] },
    /// `assets.motionBg`: the animated deck background, as the install record wrote it.
    MotionBg { raw: Value },
    /// `surface.background`: the deck's picture, with its fit, the blur baked in at install and the scrim over it.
    Background { image: String, fit: String, blur: f64, scrim_color: String, scrim_opacity: f64, pixels: Option<[u32; 2]> },
}

/// One field of the JSON that does not reach the keyboard as the JSON path drew it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Diff {
    /// The JSON path (`keycap.pressStyle`, `palette.dark.deck`, `effects.particles.kind`).
    pub path: String,
    pub kind: DiffKind,
    pub why: String,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    /// In the source; the Mew path draws it and the JSON path drew it differently or not at all.
    Redrawn,
    /// Not in the source: Mew has no construct for it.
    NotCarried,
    /// An asset kept beside the source (`Migration::assets`), which the THM compile takes as an input.
    Beside,
    /// Not drawn until C7a / C7b land the ops (`install::migrate_installed` marks them; the converter itself never does).
    PendingC7,
    /// In the source, and the compile reports it undrawn for a reason other than C7 (`install::migrate_installed`).
    Undrawn,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MigrateError(pub String);

impl std::fmt::Display for MigrateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

const BIND: &str = "the surface line names the image by the hash of its PNG, which only the host that holds the file knows; it binds the hash and writes the line";
const IGNORED: &str = "the theme.json path does not read it; the Mew path draws it";
/// A cats `scale` or `offsetX`: both apps' theme.json paths and the Mew path size and shift the cats by one formula
/// (HOSTS.md `cats:`); only Core's own theme.json build (`build_keyboard_from_theme_json`) draws them untweaked.
const CAT_TWEAK: &str = "Core's own theme.json build draws the cats untweaked; the Mew path and both apps' theme.json paths size and shift them alike";
/// A cats `seating` other than perched or a `style` other than sculpted: both apps' theme.json paths and the Mew path
/// seat and dress the cats as written; only Core's own theme.json build draws them perched in sculpted art.
const CAT_ART: &str = "Core's own theme.json build draws the cats perched in sculpted art; the Mew path and both apps' theme.json paths seat and dress them alike";
/// The path of the [`DiffKind::Redrawn`] entry for a built-in shader slowed to the speed the flash gate proves (only
/// that writes it), which `rebind` reports when the source it returns carries the slowed line.
pub(crate) const SLOWED_SHADER: &str = "surface.shader.kind";

/// The `layout` keys the migration writes from theme.json; every other layout rule lives only in the program.
pub(crate) const LAYOUT_KEYS: [&str; 3] = ["metrics", "row", "marks"];

/// Converts one installed `theme.json`. Absent fields are left out of the source (Mew's own default is the
/// domain's default for an unset key); a root that is not an object is an error.
pub fn theme_json_to_mew(theme_json: &[u8]) -> Result<Migration, MigrateError> {
    let root: Value = serde_json::from_slice(theme_json).map_err(|e| MigrateError(format!("theme.json: {e}")))?;
    let root = root.as_object().ok_or_else(|| MigrateError("theme.json: the root is not an object".into()))?;
    let mut w = Writer::default();
    w.header(root);
    let surface = obj(root, "surface");
    let keycap = obj(root, "keycap");
    let effects = obj(root, "effects");
    let pixel = surface.and_then(|s| str_at(s, "material")) == Some("pixel");
    if let Some(s) = surface {
        w.surface(s);
    }
    if let Some(p) = obj(root, "palette") {
        for mode in ["light", "dark"] {
            if let Some(tone) = obj(p, mode) {
                w.palette(mode, tone);
            }
        }
    }
    w.keycap(keycap, pixel);
    if let Some(s) = surface {
        w.lists(s, effects);
    }
    w.effects(effects, obj(root, "assets"));
    if let Some(l) = obj(root, "layout") {
        w.layout(l);
    }
    if let Some(t) = obj(root, "typography") {
        w.typography(t, pixel);
    } else if pixel {
        w.block("type", vec!["family: pixel".into()]);
    }
    w.shaders(surface, keycap, obj(root, "assets"));
    w.assets(obj(root, "assets"));
    Ok(Migration { source: w.out, diffs: w.diffs, assets: w.assets })
}

#[derive(Default)]
struct Writer {
    out: String,
    /// `fn` items and shader blocks, written after the declaration blocks.
    tail: String,
    diffs: Vec<Diff>,
    assets: Vec<AssetUse>,
}

fn obj<'a>(v: &'a Map<String, Value>, key: &str) -> Option<&'a Map<String, Value>> {
    v.get(key).and_then(Value::as_object)
}

fn str_at<'a>(v: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn num_at(v: &Map<String, Value>, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

/// A number as the builder will read it: the JSON path reads `v as f32`, and the shortest text of that `f32`
/// parses back to the same bits.
fn n(v: f64) -> String {
    format!("{}", v as f32)
}

/// The speed to write instead of `speed` when the THM flash gate would refuse the built-in shader `kind` at it, or
/// `None` when it proves it as given (or when no speed would do, which the gate then says). The schema and the Studio
/// sliders admit speeds up to 2.5, past what the gate proves for every kind at the default intensity (liquidGlass
/// above 0.23), and `TV_LIMIT` / `RED_TV_LIMIT` are the WCAG 2.3.1 bounds, so the shader is slowed to the fastest speed
/// the gate admits instead.
///
/// The rates mirror `meowpuut_kdl::shader_proof::builtin_proof` (its `BUILTIN_RATE` table, measured on the kernels the
/// apps and the gate's raster run), which this crate cannot depend on (kdl depends on it); `tests/shader_speed_gate.rs` holds the two to
/// each other, so the arithmetic below is the gate's, step for step. Values are judged after the encoder's q8 rounding
/// (`Encoder::shader_def`), at opacity 1 (the builder always writes 255), with the builder's defaults for an absent
/// field.
fn proven_builtin_speed(kind: &str, intensity: Option<f64>, speed: Option<f64>) -> Option<f32> {
    fastest_proven_speed(kind, intensity, speed).and_then(|(asked, fastest)| (fastest != asked).then_some(fastest))
}

/// The schema's fastest built-in shader speed (`meowpuut_skin::ugc_schema`, `surface.shader.speed` 0.1..=2.5).
pub const SHADER_SPEED_MAX: f64 = 2.5;

/// The fastest speed, up to [`SHADER_SPEED_MAX`], that the THM flash gate proves for the built-in shader `kind` at
/// `intensity`: what `theme_json_to_mew` writes unslowed, so a Studio speed slider ends here. `None` for a kind it does
/// not know, or an intensity past the gate's table.
pub fn builtin_speed_max(kind: &str, intensity: f64) -> Option<f32> {
    fastest_proven_speed(kind, Some(intensity), Some(SHADER_SPEED_MAX)).map(|(_, fastest)| fastest)
}

/// `speed` as the encoder rounds it, and the fastest speed at or under it that the gate proves for `kind` at
/// `intensity` ([`proven_builtin_speed`] has the arithmetic's provenance).
fn fastest_proven_speed(kind: &str, intensity: Option<f64>, speed: Option<f64>) -> Option<(f32, f32)> {
    const TV_LIMIT: f32 = 0.5;
    const RED_TV_LIMIT: f32 = 0.35;
    const MARGIN: f32 = 1.2;
    const K: [f32; 10] = [0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];
    // [luminance, saturated red] per unit of `t` at each `K`.
    let rates: [[f32; 10]; 2] = match kind {
        "liquidGlass" => [
            [0.0, 0.266, 0.444, 0.622, 0.779, 0.955, 1.350, 2.540, 6.085, 7.919],
            [0.0, 0.417, 0.789, 1.050, 1.227, 1.365, 1.500, 1.775, 3.840, 5.401],
        ],
        "waterRipple" => [
            [0.735, 0.735, 0.735, 0.735, 0.735, 0.880, 1.014, 1.253, 1.838, 3.220],
            [1.130, 1.130, 1.130, 1.130, 1.130, 1.336, 1.514, 1.818, 2.308, 4.101],
        ],
        "inkDiffusion" => [
            [0.0, 0.252, 0.471, 0.660, 0.990, 1.561, 1.828, 2.107, 2.763, 4.230],
            [0.0, 0.338, 0.675, 0.951, 1.163, 1.343, 1.500, 1.775, 3.840, 5.401],
        ],
        "filmRelief" => [
            [0.0, 0.238, 0.444, 0.622, 0.779, 0.920, 1.047, 1.270, 2.691, 4.068],
            [0.0, 0.338, 0.675, 0.951, 1.163, 1.343, 1.500, 1.775, 3.840, 5.401],
        ],
        "iridescentSilk" => [
            [0.499, 0.499, 0.499, 0.499, 0.499, 0.499, 0.499, 0.499, 0.499, 0.499],
            [0.0, 0.084, 0.208, 0.291, 0.291, 0.291, 0.291, 0.291, 0.291, 0.291],
        ],
        _ => return None,
    };
    let q8 = |v: f32| (v.clamp(0.0, 64.0) * 256.0).round() / 256.0;
    let k = q8(intensity.map_or(1.0, |v| v as f32)).max(0.0);
    let at = K.iter().position(|&g| g >= k)?;
    let proven = |s: f32| rates[0][at] * MARGIN * s <= TV_LIMIT && rates[1][at] * MARGIN * s <= RED_TV_LIMIT;
    let asked = q8(speed.map_or(1.0, |v| v as f32));
    // One q8 step at a time, so each speed is judged with the gate's own f32 products (a quotient could round across).
    let mut steps = asked * 256.0;
    while steps > 0.0 && !proven(steps / 256.0) {
        steps -= 1.0;
    }
    Some((asked, steps / 256.0))
}

/// `#L` or `#L / #D` (a pair of the same colour is written once).
fn pair(light: &str, dark: Option<&str>) -> String {
    match dark {
        Some(d) if !d.eq_ignore_ascii_case(light) => format!("{light} / {d}"),
        _ => light.to_string(),
    }
}

impl Writer {
    fn redrawn(&mut self, path: impl Into<String>, why: impl Into<String>) {
        self.diffs.push(Diff { path: path.into(), kind: DiffKind::Redrawn, why: why.into() });
    }

    fn dropped(&mut self, path: impl Into<String>, why: impl Into<String>) {
        self.diffs.push(Diff { path: path.into(), kind: DiffKind::NotCarried, why: why.into() });
    }

    /// A field `theme_keys::LEGACY_JSON` says is an asset beside the source; the table's text is the diff's.
    fn beside(&mut self, path: &str) {
        match theme_keys::legacy(path) {
            Some(Legacy::Beside(why)) => self.diffs.push(Diff { path: path.into(), kind: DiffKind::Beside, why: why.into() }),
            other => panic!("theme_keys::LEGACY_JSON classifies `{path}` as {other:?}, not as beside the source"),
        }
    }

    /// A field `theme_keys::LEGACY_JSON` says no Mew construct carries; the table's reason is the diff's.
    fn not_carried(&mut self, path: &str) {
        match theme_keys::legacy(path) {
            Some(Legacy::NotCarried(why)) => self.dropped(path, why),
            other => panic!("theme_keys::LEGACY_JSON classifies `{path}` as {other:?}, not as not carried"),
        }
    }

    fn block(&mut self, head: &str, lines: Vec<String>) {
        if lines.is_empty() {
            return;
        }
        self.out.push_str(head);
        self.out.push_str(" {\n");
        for line in lines {
            self.out.push_str("  ");
            self.out.push_str(&line);
            self.out.push('\n');
        }
        self.out.push_str("}\n\n");
    }

    fn header(&mut self, root: &Map<String, Value>) {
        let meta = obj(root, "meta");
        match meta.and_then(|m| str_at(m, "base")).filter(|b| *b != "current") {
            Some(base) => self.out.push_str(&format!("@meow 8.0 base {base} for keyboard.theme\n\n")),
            None => self.out.push_str("@meow 8.0 for keyboard.theme\n\n"),
        }
        if let Some(meta) = meta {
            for key in ["id", "name", "author"] {
                if meta.contains_key(key) {
                    self.not_carried(&format!("meta.{key}"));
                }
            }
        }
    }

    fn surface(&mut self, s: &Map<String, Value>) {
        let mut lines = Vec::new();
        if let Some(mat) = str_at(s, "material") {
            match num_at(s, "materialStrength") {
                Some(ms) => {
                    lines.push(format!("material: {mat} {}", n(ms)));
                    // At 1.0 both paths hold the texture and the tint at full strength.
                    if ms != 1.0 {
                        self.redrawn(
                        "surface.materialStrength",
                        "the JSON path kept the texture at full strength (material_ms 1.0) and used the value only for \
                         the tint; Mew applies it to both, capping the tint at 1.0",
                        );
                    }
                }
                None => lines.push(format!("material: {mat}")),
            }
        }
        if let Some(shape) = str_at(s, "glassShape") {
            match str_at(s, "glassStrength") {
                Some(strength) => lines.push(format!("glass: {shape} {strength}")),
                None => lines.push(format!("glass: {shape}")),
            }
        }
        if let Some(bs) = str_at(s, "barStyle") {
            lines.push(format!("barStyle: {bs}"));
            if bs != "capsule" {
                self.redrawn("surface.barStyle", IGNORED);
            }
        }
        let mut bar_glass = Vec::new();
        if let Some(o) = num_at(s, "barOpacity") {
            bar_glass.push(format!("opacity {}", n(o)));
            self.redrawn("surface.barOpacity", IGNORED);
        }
        if let Some(b) = num_at(s, "barBorderWidth") {
            bar_glass.push(format!("border {}pt", n(b)));
            self.redrawn("surface.barBorderWidth", IGNORED);
        }
        if !bar_glass.is_empty() {
            lines.push(format!("barGlass: {}", bar_glass.join(" ")));
        }
        if let Some(dc) = str_at(s, "deckCorner") {
            lines.push(format!("deckCorner: {dc}"));
        }
        if let Some(dr) = num_at(s, "deckRadius") {
            lines.push(format!("deckRadius: {}pt", n(dr)));
        }
        if let Some(sh) = obj(s, "shader") {
            if let Some(kind) = str_at(sh, "kind") {
                let mut line = format!("shader: {kind}");
                // With no built-in shader its settings draw nothing on either path.
                let drawn = kind != "none";
                let slowed = proven_builtin_speed(kind, num_at(sh, "intensity"), num_at(sh, "speed"));
                for (key, word) in [("intensity", ""), ("speed", "speed "), ("scale", "scale ")] {
                    let given = num_at(sh, key);
                    let written = if key == "speed" { slowed.map(f64::from).or(given) } else { given };
                    if let Some(v) = written {
                        line.push_str(&format!(" {word}{}x", n(v)));
                    }
                    if drawn && given.is_some_and(|v| v != 1.0) {
                        self.redrawn(format!("surface.shader.{key}"), IGNORED);
                    }
                }
                if let Some(s) = slowed {
                    // Listed on `kind`, not `speed`: with the speed taken out the builder's default 1.0 is still too
                    // fast for this kind, so only the shader's absence draws alike on both paths.
                    self.redrawn(
                        SLOWED_SHADER,
                        format!("slowed to speed {}, the fastest the flash gate proves for this shader", n(f64::from(s))),
                    );
                }
                if let Some(t) = str_at(sh, "tint") {
                    line.push(' ');
                    line.push_str(&pair(t, str_at(sh, "darkTint")));
                    if drawn {
                        self.redrawn("surface.shader.tint", IGNORED);
                        if sh.contains_key("darkTint") {
                            self.redrawn("surface.shader.darkTint", IGNORED);
                        }
                    }
                } else if sh.contains_key("darkTint") {
                    self.dropped("surface.shader.darkTint", "Mew writes a dark tint after its light tint; this theme has no light tint");
                }
                lines.push(line);
            }
        }
        if let Some(ci) = obj(s, "circadian") {
            if let Some(line) = circadian(ci) {
                lines.push(line);
                self.redrawn("surface.circadian", "the tint follows the day since C7a; the theme.json path drew none");
            }
        }
        if let Some(bg) = obj(s, "background") {
            for key in bg.keys() {
                self.beside(&format!("surface.background.{key}"));
            }
            if let Some(image) = str_at(bg, "image") {
                let pixels = bg.get("pixels").and_then(Value::as_array).and_then(|a| Some([a.first()?.as_u64()? as u32, a.get(1)?.as_u64()? as u32]));
                self.assets.push(AssetUse::Background {
                    image: image.into(),
                    fit: str_at(bg, "fit").unwrap_or("cover").into(),
                    blur: num_at(bg, "blur").unwrap_or(0.0),
                    scrim_color: str_at(bg, "scrimColor").unwrap_or("#000000").into(),
                    scrim_opacity: num_at(bg, "scrimOpacity").unwrap_or(0.0),
                    pixels,
                });
            }
        }
        self.block("surface", lines);
    }

    fn palette(&mut self, mode: &str, t: &Map<String, Value>) {
        let at = |key: &str| format!("palette.{mode}.{key}");
        let mut lines = Vec::new();
        if let Some(deck) = t.get("deck").and_then(Value::as_array) {
            let stops: Vec<&str> = deck.iter().filter_map(Value::as_str).collect();
            if !stops.is_empty() {
                let mut line = format!("deck: {}", stops.join(" -> "));
                for i in 2..stops.len() {
                    self.redrawn(at(&format!("deck.{i}")), "the JSON path drew only the first two stops; Mew draws them all");
                }
                if let Some(a) = num_at(t, "deckAngle") {
                    line.push_str(&format!(" @ {}deg", n(a)));
                }
                lines.push(line);
            }
        }
        if let Some(bar) = str_at(t, "barBg") {
            let mut line = format!("bar: {bar}");
            if let Some(ink) = str_at(t, "ink") {
                line.push_str(&format!(" ink {ink}"));
                if let Some(sec) = str_at(t, "inkSecondary") {
                    line.push_str(&format!(" / {sec}"));
                }
            } else if t.contains_key("inkSecondary") {
                self.dropped(at("inkSecondary"), "Mew writes the secondary ink after the primary; this theme has none");
            }
            lines.push(line);
        }
        if let Some(pill) = t.get("pill").and_then(Value::as_array) {
            let stops: Vec<&str> = pill.iter().filter_map(Value::as_str).collect();
            if let Some(top) = stops.first() {
                let mut line = format!("pill: {top}");
                if let Some(bot) = stops.get(1) {
                    line.push_str(&format!(" -> {bot}"));
                }
                for i in 2..stops.len() {
                    self.dropped(at(&format!("pill.{i}")), "the pill has two stops; the JSON path and Mew both draw the first two");
                }
                if let Some(text) = str_at(t, "pillText") {
                    line.push_str(&format!(" text {text}"));
                }
                lines.push(line);
            }
        }
        if let Some(ch) = str_at(t, "keyChar") {
            let mut line = format!("keys: {ch}");
            for (key, word) in [("keyUtility", "util"), ("keyText", "text"), ("keyBorder", "border"), ("accent", "accent")] {
                if let Some(c) = str_at(t, key) {
                    line.push_str(&format!(" {word} {c}"));
                }
            }
            lines.push(line);
        } else {
            for key in ["keyUtility", "keyText", "keyBorder", "accent"] {
                if let Some(c) = str_at(t, key) {
                    if key == "accent" {
                        lines.push(format!("accent: {c}"));
                    } else {
                        self.dropped(at(key), "Mew writes key colours after the character key colour; this theme has none");
                    }
                }
            }
        }
        // Core derives the increased-contrast pill; a stored one is only a difference when it is not that colour.
        if let Some(stored) = str_at(t, "contrastPill") {
            let derived = match (pill_bottom(t), str_at(t, "accent").and_then(rgb)) {
                (Some(p), Some(a)) => Some(meowpuut_skin::ugc_schema::derive_contrast_pill(p, a)),
                _ => None,
            };
            if derived.is_none_or(|d| !d.eq_ignore_ascii_case(stored)) {
                match theme_keys::legacy(&at("contrastPill")) {
                    Some(Legacy::Derived(why)) => self.dropped(at("contrastPill"), why),
                    other => panic!("theme_keys::LEGACY_JSON classifies `{}` as {other:?}, not as derived", at("contrastPill")),
                }
            }
        }
        self.block(&format!("palette {mode}"), lines);
    }

    fn keycap(&mut self, kc: Option<&Map<String, Value>>, pixel: bool) {
        let empty = Map::new();
        let kc = kc.unwrap_or(&empty);
        let mut lines = Vec::new();
        let mut style = Vec::new();
        if pixel {
            // The JSON path draws a pixel deck with stepped keys whatever `keycap.shape` says.
            style.push("shape stepped".to_string());
        } else if let Some(shape) = str_at(kc, "shape") {
            style.push(format!("shape {shape}"));
        }
        if let Some(rim) = str_at(kc, "rim") {
            style.push(format!("rim {rim}"));
        }
        if let Some(profile) = str_at(kc, "profile") {
            style.push(format!("profile {profile}"));
        }
        if let Some(r) = num_at(kc, "cornerRadius") {
            style.push(format!("r {}", n(r)));
        }
        if let Some(o) = num_at(kc, "opacity") {
            style.push(format!("opacity {}", n(o)));
        }
        if let Some(s) = num_at(kc, "shadow") {
            style.push(format!("shadow {}", n(s)));
        }
        if let Some(b) = num_at(kc, "borderWidth") {
            style.push(format!("border {}pt", n(b)));
        }
        if let Some(p) = str_at(kc, "pressStyle") {
            style.push(format!("press {p}"));
            if p != "tint" {
                self.redrawn("keycap.pressStyle", IGNORED);
            }
        }
        if !style.is_empty() {
            lines.push(format!("style: {}", style.join(" ")));
        }
        if let Some(sc) = obj(kc, "sculpt") {
            let mut words = Vec::new();
            if let Some(d) = num_at(sc, "depth") {
                words.push(format!("depth {}pt", n(d)));
            }
            match (str_at(sc, "skirtColor"), str_at(sc, "darkSkirtColor")) {
                (Some(l), d) => words.push(format!("skirt {}", pair(l, d))),
                (None, Some(_)) => self.dropped(
                    "keycap.sculpt.darkSkirtColor",
                    "Mew writes the dark skirt after the light one; this theme has no light skirt",
                ),
                (None, None) => {}
            }
            if let Some(a) = num_at(sc, "lightAngle") {
                words.push(format!("light {}deg", n(a)));
                self.redrawn("keycap.sculpt.lightAngle", "the skirt's offset follows the light's angle (C7b); the theme.json path used the default");
            }
            if let Some(l) = str_at(sc, "legendStyle") {
                words.push(format!("legend {l}"));
                if l != "flat" {
                    self.redrawn("keycap.sculpt.legendStyle", IGNORED);
                }
            }
            if let Some(o) = str_at(sc, "ornament") {
                words.push(format!("ornament {o}"));
                if o != "none" {
                    self.redrawn("keycap.sculpt.ornament", IGNORED);
                }
            }
            if let Some(s) = num_at(sc, "subsurface") {
                words.push(format!("subsurface {}", n(s)));
                if s > 0.02 {
                    self.redrawn("keycap.sculpt.subsurface", IGNORED);
                }
            }
            if !words.is_empty() {
                lines.push(format!("sculpt: {}", words.join(" ")));
            }
        }
        if let Some(sp) = obj(kc, "spatial") {
            if let Some(line) = spatial(sp) {
                lines.push(line);
                self.redrawn("keycap.spatial", IGNORED);
            }
        }
        if let Some(ar) = obj(kc, "artisan") {
            for (target, entry) in ar {
                let Some(e) = entry.as_object() else { continue };
                let mut words = Vec::new();
                if let Some(m) = str_at(e, "motif") {
                    words.push(format!("motif {m}"));
                }
                if let Some(a) = str_at(e, "accent") {
                    words.push(format!("accent {}", pair(a, str_at(e, "darkAccent"))));
                }
                if let Some(r) = num_at(e, "resinDepth") {
                    words.push(format!("resin {}", n(r)));
                }
                lines.push(format!("artisan {target} {{ {} }}", words.join(" ")));
                self.redrawn("keycap.artisan", IGNORED);
            }
        }
        if let Some(pp) = obj(kc, "popup") {
            let mut words = Vec::new();
            if let Some(shape) = str_at(pp, "shape") {
                words.push(shape.to_string());
            }
            for (key, dark) in [("fill", "darkFill"), ("text", "darkText")] {
                match (str_at(pp, key), str_at(pp, dark)) {
                    (Some(l), d) => words.push(format!("{key} {}", pair(l, d))),
                    (None, Some(_)) => {
                        self.dropped(format!("keycap.popup.{dark}"), "Mew writes the dark colour after the light one; this theme has no light colour");
                    }
                    (None, None) => {}
                }
            }
            if let Some(b) = str_at(pp, "border") {
                words.push(format!("border {b}"));
            }
            if let Some(s) = num_at(pp, "scale") {
                words.push(format!("scale {}", n(s)));
            }
            // The builder keeps the balloon's shape and scale undrawn (`apply_keycap_line`): only its colours differ.
            for key in pp.keys().filter(|k| !matches!(k.as_str(), "shape" | "scale")) {
                self.redrawn(format!("keycap.popup.{key}"), IGNORED);
            }
            if !words.is_empty() {
                lines.push(format!("popup: {}", words.join(" ")));
            }
        }
        if let Some(ov) = obj(kc, "overrides") {
            let mut ordered: Vec<(&String, &Value)> = ov.iter().collect();
            ordered.sort_by_key(|(target, _)| (meowpuut_skin::ugc_schema::override_emit_rank(target), (*target).as_str()));
            for (target, entry) in ordered {
                let Some(e) = entry.as_object() else { continue };
                let mut words = Vec::new();
                // The theme.json path never read `keycap.overrides`; the Mew path draws what is written.
                let path = |field: &str| format!("keycap.overrides.{target}.{field}");
                match (str_at(e, "fill"), str_at(e, "fill2")) {
                    (Some(f), Some(f2)) => {
                        words.push(format!("fill {f} -> {f2}"));
                        self.redrawn(path("fill"), IGNORED);
                        self.redrawn(path("fill2"), IGNORED);
                    }
                    (Some(f), None) => {
                        words.push(format!("fill {f}"));
                        self.redrawn(path("fill"), IGNORED);
                    }
                    (None, Some(_)) => self.dropped(path("fill2"), "a second fill colour needs a first one; Mew writes `fill A -> B`"),
                    (None, None) => {}
                }
                for key in ["text", "border", "glow"] {
                    if let Some(c) = str_at(e, key) {
                        words.push(format!("{key} {c}"));
                        self.redrawn(path(key), IGNORED);
                    }
                }
                if let Some(r) = num_at(e, "cornerRadius") {
                    words.push(format!("r {}", n(r)));
                    self.redrawn(path("cornerRadius"), IGNORED);
                }
                if e.contains_key("label") {
                    self.not_carried(&format!("keycap.overrides.{target}.label"));
                }
                if !words.is_empty() {
                    lines.push(format!("override {target} {{ {} }}", words.join(" ")));
                }
            }
        }
        self.block("keycap", lines);
    }

    /// `layers`, `motifs` and `rigs`: list blocks the builder keeps undrawn (`theme_keys::list_block`), written in
    /// the 6.0 grammar the Mew declaration layer keeps.
    fn lists(&mut self, s: &Map<String, Value>, effects: Option<&Map<String, Value>>) {
        let mut theme = Map::new();
        let mut surface = Map::new();
        for key in ["layers", "motifs"] {
            if let Some(v) = s.get(key) {
                surface.insert(key.into(), v.clone());
            }
        }
        theme.insert("surface".into(), Value::Object(surface));
        if let Some(rigs) = effects.and_then(|e| e.get("rigs")) {
            theme.insert("effects".into(), serde_json::json!({ "rigs": rigs }));
        }
        for (key, path) in [("layers", "surface.layers"), ("motifs", "surface.motifs")] {
            if s.get(key).and_then(Value::as_array).is_some_and(|a| !a.is_empty()) {
                self.redrawn(path, "the layers and motifs are drawn since C7a; the theme.json path drew none");
            }
        }
        if let Some(rigs) = effects.and_then(|e| e.get("rigs")).and_then(Value::as_array) {
            for i in (0..rigs.len()).rev() {
                self.redrawn(format!("effects.rigs.{i}"), "the rigs are drawn since C7b where it has the art (the install list names the rest); the theme.json path drew none");
            }
        }
        for name in ["layers", "motifs", "rigs"] {
            let lines = legacy_block(&Value::Object(theme.clone()), name);
            self.block(name, lines);
        }
    }

    fn effects(&mut self, e: Option<&Map<String, Value>>, assets: Option<&Map<String, Value>>) {
        let empty = Map::new();
        let e = e.unwrap_or(&empty);
        let mut lines = Vec::new();
        if let Some(on) = e.get("keyPopups").and_then(Value::as_bool) {
            lines.push(format!("popups: {}", if on { "on" } else { "off" }));
            if !on {
                self.redrawn("effects.keyPopups", IGNORED);
            }
        }
        if let Some(pe) = obj(e, "pressEffect") {
            if let Some(kind) = str_at(pe, "kind") {
                lines.push(format!("press: {}", pulse(kind, pe, "durationMs")));
                if kind != "none" {
                    for key in pe.keys() {
                        self.redrawn(format!("effects.pressEffect.{key}"), IGNORED);
                    }
                }
            }
        }
        if let Some(kl) = obj(e, "keyLight") {
            if let Some(kind) = str_at(kl, "kind") {
                lines.push(format!("keyLight: {}", pulse(kind, kl, "decayMs")));
                if kind != "none" {
                    for key in kl.keys() {
                        self.redrawn(format!("effects.keyLight.{key}"), IGNORED);
                    }
                }
            }
        }
        if let Some(tr) = obj(e, "triggers") {
            let mut words = Vec::new();
            if let Some(r) = str_at(tr, "onReturn") {
                words.push(format!("return {r}"));
                if r != "none" {
                    self.redrawn("effects.triggers.onReturn", IGNORED);
                }
            }
            if let Some(s) = str_at(tr, "onSpace") {
                words.push(format!("space {s}"));
                if s != "none" {
                    self.redrawn("effects.triggers.onSpace", IGNORED);
                }
            }
            if !words.is_empty() {
                lines.push(format!("triggers: {}", words.join(" ")));
            }
        }
        if let Some(sd) = obj(e, "sound") {
            lines.extend(legacy_line(&serde_json::json!({ "effects": { "sound": sd } }), "effects", "sound"));
        }
        if let Some(k) = obj(e, "kinematics") {
            let mut words = Vec::new();
            for (key, word) in [("stiffness", "stiffness"), ("damping", "damping"), ("sinkDepth", "sink"), ("neighborRipple", "ripple")] {
                if let Some(v) = num_at(k, key) {
                    words.push(format!("{word} {}", n(v)));
                }
            }
            if let Some(t) = num_at(k, "edgeTilt") {
                words.push(format!("tilt {}deg", n(t)));
                if t != 0.0 {
                    self.redrawn("effects.kinematics.edgeTilt", IGNORED);
                }
            }
            if !words.is_empty() {
                lines.push(format!("kinematics: {}", words.join(" ")));
            }
        }
        if let Some(sc) = obj(e, "scene") {
            let line = legacy_line(&serde_json::json!({ "effects": { "scene": sc } }), "effects", "scene");
            if !line.is_empty() {
                self.redrawn("effects.scene", "the living scenes are drawn since C7b where it has the art (the install list names the rest); the theme.json path drew none");
            }
            lines.extend(line);
        }
        if let Some(pt) = obj(e, "particles") {
            if let Some(kind) = str_at(pt, "kind") {
                let mut line = format!("particles: {kind}");
                if let Some(d) = num_at(pt, "density") {
                    line.push_str(&format!(" {}x", n(d)));
                }
                let list = |key| {
                    pt.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                };
                match (list("light"), list("dark")) {
                    (Some(l), Some(d)) => line.push_str(&format!(" [{l}] / [{d}]")),
                    (Some(l), None) => line.push_str(&format!(" [{l}]")),
                    (None, Some(_)) => self.dropped("effects.particles.dark", "Mew writes the dark colours after the light ones; this theme has none"),
                    (None, None) => {}
                }
                // The colour lists stay undrawn (`apply_effects_line`); kind and density draw unless the kind is none.
                if kind != "none" {
                    for key in ["kind", "density"].into_iter().filter(|k| pt.contains_key(*k)) {
                        self.redrawn(format!("effects.particles.{key}"), IGNORED);
                    }
                }
                lines.push(line);
            }
        }
        if let Some(cats) = assets.and_then(|a| obj(a, "cats")) {
            if let Some(line) = self.cats(cats) {
                lines.push(line);
            }
        }
        if let Some(stage) = obj(e, "stage") {
            for key in stage.keys() {
                self.not_carried(&format!("effects.stage.{key}"));
            }
        }
        self.block("effects", lines);
    }

    fn cats(&mut self, c: &Map<String, Value>) -> Option<String> {
        const ARTS: [&str; 4] = ["sculpted", "classic", "pixel", "centenary"];
        let seating = str_at(c, "seating")?;
        let mut line = format!("cats: {seating}");
        if seating != "perched" {
            self.redrawn("assets.cats.seating", CAT_ART);
        }
        match str_at(c, "style") {
            Some(style) if ARTS.contains(&style) => {
                line.push_str(&format!(" style {style}"));
                if style != "sculpted" {
                    self.redrawn("assets.cats.style", CAT_ART);
                }
            }
            Some(style) => self.dropped("assets.cats.style", format!("the keyboard has no `{style}` cat art")),
            None => {}
        }
        // Redrawn against Core's own theme.json build, which draws untweaked cats; both apps read the two fields.
        if let Some(s) = num_at(c, "scale") {
            line.push_str(&format!(" scale {}", n(s)));
            if s != 1.0 {
                self.redrawn("assets.cats.scale", CAT_TWEAK);
            }
        }
        if let Some(o) = num_at(c, "offsetX") {
            line.push_str(&format!(" offset {}", n(o)));
            if o != 0.0 {
                self.redrawn("assets.cats.offsetX", CAT_TWEAK);
            }
        }
        if let Some(sprites) = obj(c, "sprites") {
            for name in sprites.keys() {
                self.not_carried(&format!("assets.cats.sprites.{name}"));
            }
        }
        Some(line)
    }

    fn layout(&mut self, l: &Map<String, Value>) {
        for key in ["deckMode", "stageRatio"] {
            if l.contains_key(key) {
                self.not_carried(&format!("layout.{key}"));
            }
        }
        let theme = serde_json::json!({ "layout": l });
        let lines = LAYOUT_KEYS.into_iter().flat_map(|key| legacy_line(&theme, "layout", key)).collect();
        self.block("layout", lines);
    }

    fn typography(&mut self, t: &Map<String, Value>, pixel: bool) {
        let mut lines = Vec::new();
        if pixel {
            // The JSON path draws a pixel deck in the pixel face whatever `fontFamily` says.
            lines.push("family: pixel".to_string());
        } else if let Some(f) = str_at(t, "fontFamily") {
            lines.push(format!("family: {f}"));
            if f == "pixel" {
                self.redrawn("typography.fontFamily", "the JSON path drew `pixel` in the monospaced system face; Mew draws the pixel face");
            }
        }
        if let Some(w) = str_at(t, "fontWeight") {
            lines.push(format!("weight: {w}"));
        }
        if let Some(c) = str_at(t, "caseDisplay") {
            lines.push(format!("case: {c}"));
            if c != "auto" {
                self.redrawn("typography.caseDisplay", IGNORED);
            }
        }
        let scales: Vec<Option<f64>> = ["keyScale", "utilityScale", "candidateScale"].iter().map(|k| num_at(t, k)).collect();
        // `scale K [/ U [/ C]]` fills from the left; an unset scale before a set one is written as 1, its default.
        if let Some(last) = scales.iter().rposition(Option::is_some) {
            let parts: Vec<String> = scales[..=last].iter().map(|s| n(s.unwrap_or(1.0))).collect();
            lines.push(format!("scale: {}", parts.join(" / ")));
        }
        self.block("type", lines);
    }

    /// `surface.deckShader` (or `assets.customShader`, which replaces it at install) and `keycap.capShader` as Mew
    /// `fn`s bound with `use`.
    fn shaders(&mut self, s: Option<&Map<String, Value>>, kc: Option<&Map<String, Value>>, assets: Option<&Map<String, Value>>) {
        let surface_deck = s.and_then(|s| obj(s, "deckShader"));
        let custom = assets.and_then(|a| obj(a, "customShader"));
        // B-05: a non-empty local `assets.customShader` wins and install removes `surface.deckShader`.
        let custom_wins = custom.is_some_and(|c| str_at(c, "code").is_some_and(|code| !code.trim().is_empty()));
        let deck = if custom_wins { custom.map(|d| ("assets.customShader", d)) } else { surface_deck.map(|d| ("surface.deckShader", d)) };
        if let (true, Some(replaced)) = (custom_wins, surface_deck) {
            self.dropped("surface.deckShader.code", "replaced by assets.customShader at install (B-05)");
            if replaced.contains_key("opacity") {
                self.dropped("surface.deckShader.opacity", "replaced by assets.customShader at install (B-05)");
            }
        }
        let cap = kc.and_then(|k| obj(k, "capShader").map(|d| ("keycap.capShader", d)));
        for (point, found) in [(Point::Deck, deck), (Point::Cap, cap)] {
            let Some((path, shader)) = found else { continue };
            let Some(code) = str_at(shader, "code") else { continue };
            match legacy_shader::translate(code, point) {
                Ok(t) => {
                    self.tail.push_str(&t.items);
                    let pct = num_at(shader, "opacity").map_or(String::new(), |o| format!(" @ {}%", n(o * 100.0)));
                    self.tail.push_str(&format!("{}{pct} {{ use {} }}\n\n", point.block(), t.entry));
                    let mut why = String::from("the theme.json path does not run custom shaders; the Mew path draws it");
                    for note in &t.notes {
                        why.push_str("; ");
                        why.push_str(note);
                    }
                    self.redrawn(format!("{path}.code"), why);
                    if shader.contains_key("opacity") {
                        self.redrawn(format!("{path}.opacity"), IGNORED);
                    }
                }
                Err(e) => {
                    self.dropped(format!("{path}.code"), format!("the legacy shader does not translate to a Mew fn: {e}"));
                    if shader.contains_key("opacity") {
                        self.dropped(format!("{path}.opacity"), "its shader is not carried");
                    }
                }
            }
        }
        let tail = std::mem::take(&mut self.tail);
        self.out.push_str(&tail);
    }

    fn assets(&mut self, a: Option<&Map<String, Value>>) {
        let Some(a) = a else { return };
        if a.contains_key("sounds") {
            self.not_carried("assets.sounds");
        }
        // The surface images (C7a) and the motion background are written `img:<sha256 of the file>`, and the install
        // record names them by file: the host gives the hashes ([`crate::install::bind_images`],
        // [`crate::rebind::rebind_edited_theme_with_media`]), so they travel beside the source.
        for key in ["spaceMark", "leftEnd", "rightEnd"] {
            let Some(piece) = obj(a, key) else { continue };
            let (Some(image), Some(size)) = (str_at(piece, "image"), piece.get("size").and_then(Value::as_array)) else {
                self.dropped(format!("assets.{key}"), "the image or its size is missing");
                continue;
            };
            let side = |i: usize| size.get(i).and_then(Value::as_f64).unwrap_or(0.0);
            self.diffs.push(Diff { path: format!("assets.{key}"), kind: DiffKind::Beside, why: BIND.into() });
            self.assets.push(AssetUse::SurfaceImage { slot: key.into(), image: image.into(), size: [side(0), side(1)] });
        }
        if let Some(bg) = a.get("motionBg") {
            self.diffs.push(Diff { path: "assets.motionBg".into(), kind: DiffKind::Beside, why: BIND.into() });
            self.assets.push(AssetUse::MotionBg { raw: bg.clone() });
        }
        if let Some(skin) = obj(a, "keycapSkin") {
            self.beside("assets.keycapSkin");
            if let Some(image) = str_at(skin, "image") {
                self.assets.push(AssetUse::KeycapSkin { image: image.into(), inset: num_at(skin, "inset").unwrap_or(8.0) });
            }
        }
        if let Some(font) = obj(a, "font") {
            self.beside("assets.font");
            if let Some(file) = str_at(font, "file") {
                self.assets.push(AssetUse::Font { file: file.into() });
            }
        }
    }
}

fn rgb(hex: &str) -> Option<[u8; 3]> {
    let h = hex.strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// The bottom colour of a palette's `pill` pair.
fn pill_bottom(t: &Map<String, Value>) -> Option<[u8; 3]> {
    rgb(t.get("pill")?.as_array()?.get(1)?.as_str()?)
}

/// `press` / `keyLight`: `<kind> [#L [/ #D]] [Ix] [Nms]`.
fn pulse(kind: &str, p: &Map<String, Value>, ms_key: &str) -> String {
    let mut line = kind.to_string();
    if let Some(c) = str_at(p, "color") {
        line.push(' ');
        line.push_str(&pair(c, str_at(p, "darkColor")));
    }
    if let Some(i) = num_at(p, "intensity") {
        line.push_str(&format!(" {}x", n(i)));
    }
    if let Some(ms) = num_at(p, ms_key) {
        line.push_str(&format!(" {}ms", n(ms)));
    }
    line
}

fn circadian(ci: &Map<String, Value>) -> Option<String> {
    if !ci.get("enabled").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let theme = serde_json::json!({ "surface": { "circadian": ci } });
    legacy_line(&theme, "surface", "circadian").into_iter().next()
}

fn spatial(sp: &Map<String, Value>) -> Option<String> {
    let theme = serde_json::json!({ "keycap": { "spatial": sp } });
    legacy_line(&theme, "keycap", "spatial").into_iter().next()
}

/// The lines of one block as the 6.0 formatter (`ugc_dsl::format_canonical_theme`) writes them, for the keys the
/// builder keeps undrawn or leaves to the host: one formatter for their grammar, not two.
fn legacy_block(theme: &Value, block: &str) -> Vec<String> {
    let text = format_partial(theme);
    let mut lines = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if !inside {
            inside = line == format!("{block} {{");
            continue;
        }
        if line == "}" {
            break;
        }
        lines.push(line.trim().to_string());
    }
    lines
}

fn legacy_line(theme: &Value, block: &str, key: &str) -> Vec<String> {
    let prefix = format!("{key}:");
    legacy_block(theme, block).into_iter().filter(|l| l.starts_with(&prefix)).collect()
}

/// `format_canonical_theme` wants every top-level section; the ones not asked for are empty and their lines unused.
fn format_partial(theme: &Value) -> String {
    let mut full = serde_json::json!({
        "meta": {}, "surface": {}, "keycap": {}, "layout": {}, "typography": {}, "effects": {},
        "palette": { "light": { "deck": [], "pill": [] }, "dark": { "deck": [], "pill": [] } },
    });
    if let (Some(dst), Some(src)) = (full.as_object_mut(), theme.as_object()) {
        for (k, v) in src {
            dst.insert(k.clone(), v.clone());
        }
    }
    meowpuut_skin::ugc_dsl::format_canonical_theme(&full).expect("every section the 6.0 formatter requires is present")
}
