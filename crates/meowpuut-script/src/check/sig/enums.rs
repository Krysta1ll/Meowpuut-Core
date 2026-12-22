//! Closed enums (HOSTS.md §3.3, CANVAS.md §9.2), option records (HOSTS.md
//! §3.1, CANVAS.md §9.2), the phrase table `L.*` (HOSTS.md §3.4) and the
//! event payloads (CANVAS.md §7.1). Each is the only copy in this crate.

use super::{OptField, Ty};

pub const CAT: &[&str] = &["mimimo", "momo"];
pub const POSE: &[&str] = &[
    "sit", "walk", "run", "sleep", "loaf", "stretch", "blink", "puff", "glide", "tumble", "cheer", "sad", "peek",
];
pub const ICON: &[&str] = &[
    "phone", "mail", "camera", "music", "map", "clock", "calendar", "photos", "settings", "browser", "messages",
    "notes", "weather", "wallet", "files", "video", "game", "book", "paw", "fish", "heart", "star", "moon", "sun",
    "bolt", "leaf", "cloud", "drop", "zzz", "note", "flag",
];
pub const SOUND: &[&str] = &["pop", "chime", "thud", "drip", "tock"];
pub const HAPTIC: &[&str] = &["light", "medium", "heavy"];
pub const HAPTIC_SEG_KIND: &[&str] = &["tap", "buzz"];
pub const OUTLINE: &[&str] = &["rect", "rrect", "squircle", "stepped", "chamfer", "wave", "cloud"];
pub const BACKDROP_MAT: &[&str] = &["glass", "frosted", "enamel", "acrylic", "holographic"];
// G-06: 16 blend modes in wire order 0..=15 (CANVAS.md §8.6).
pub const BLEND_MODE: &[&str] = &[
    "normal",
    "clear",
    "add",
    "erase",
    "multiply",
    "screen",
    "overlay",
    "darken",
    "lighten",
    "dodge",
    "burn",
    "hardLight",
    "softLight",
    "difference",
    "exclusion",
    "mask",
];
/// `ANIM_AMBIENT.anim_kind` 1..=12 in order (`MDL1.md` §6 items 3 and 6); the position + 1 is the code.
pub const AMBIENT_KIND: &[&str] =
    &["breathe", "drift", "pulse", "spin", "pendulum", "piston", "scroll", "flicker", "hue", "level", "squash", "aim"];
/// `ANIM_AMBIENT.bind_signal` 0..=7.
pub const AMBIENT_BIND: &[&str] = &["none", "tapCount", "wpm", "combo", "energy", "idleAge", "tapPulse", "lastHit"];

pub const ALIGN: &[&str] = &["left", "center", "right"];
pub const BASELINE: &[&str] = &["top", "middle", "alphabetic"];
pub const WEIGHT: &[&str] = &["regular", "bold"];
pub const CLOCK_FORMAT: &[&str] = &["hm", "h", "m", "weekday", "monthDay"];
pub const NOTE_SCALE: &[&str] = &["theme", "pentatonic", "major"];
pub const NOTE_VOICE: &[&str] =
    &["theme", "musicBox", "kalimba", "guzheng", "hangDrum", "glass", "bubble", "wood", "retro8bit"];
pub const EASE: &[&str] = &["in", "out", "inOut", "spring", "bounce"];

/// `device.scheme`, `device.locale` (§11.5).
pub const APPEARANCE: &[&str] = &["light", "dark"];
pub const LOCALE: &[&str] = &["zh", "en", "ja"];
/// `session.kind` (HOSTS.md §3.5) and the `cart.session` domain.
pub const SESSION_KIND: &[&str] = &["focus", "countdown", "charge", "outing"];
/// `t.phase` of `on touch(t)` (`CANVAS.md` §7.1, G-17).
pub const TOUCH_PHASE: &[&str] = &["down", "move", "up", "cancel"];
/// `touch.swipe` direction (`CANVAS.md` §7.3, G-17).
pub const TOUCH_SWIPE: &[&str] = &["none", "left", "right", "up", "down"];

/// The phrase table `L.*`: every name, in the table's order. Each is `text`.
pub const PHRASES: [&str; 20] = [
    "ready", "new", "tapToStart", "playAnyKey", "tapToRetry", "drawHere", "go", "battery", "paused", "charging",
    "gameOver", "focus", "win", "rest", "score", "done", "best", "today", "level", "cat",
];
/// Glyphs of the longest phrase in any language (HOSTS.md §3.4).
pub const PHRASE_GLYPHS: u64 = 12;

const fn opt(name: &'static str, ty: Ty) -> OptField {
    OptField { name, ty }
}

/// `Fill = {outline: num = 0, to: color, angle: num = 90deg, squircle: bool = false}`
pub const FILL: &[OptField] = &[
    opt("outline", Ty::Num),
    opt("to", Ty::Color),
    opt("angle", Ty::Num),
    opt("squircle", Ty::Bool),
];
pub const GRAD_OPTS: &[OptField] = &[
    opt("angle", Ty::Num),
    opt("shape", Ty::Enum(OUTLINE)),
    opt("r", Ty::Num),
    opt("c2", Ty::Color),
    opt("c3", Ty::Color),
    opt("c4", Ty::Color),
    opt("c5", Ty::Color),
    opt("c6", Ty::Color),
    opt("c7", Ty::Color),
    opt("t1", Ty::Num),
    opt("t2", Ty::Num),
    opt("t3", Ty::Num),
    opt("t4", Ty::Num),
    opt("t5", Ty::Num),
    opt("t6", Ty::Num),
    opt("outline", Ty::Num),
];
pub const RAD_OPTS: &[OptField] = &[
    opt("x", Ty::Num),
    opt("y", Ty::Num),
    opt("w", Ty::Num),
    opt("h", Ty::Num),
    opt("shape", Ty::Enum(OUTLINE)),
    opt("r", Ty::Num),
    opt("c2", Ty::Color),
    opt("c3", Ty::Color),
    opt("c4", Ty::Color),
    opt("c5", Ty::Color),
    opt("t1", Ty::Num),
    opt("t2", Ty::Num),
    opt("t3", Ty::Num),
    opt("t4", Ty::Num),
];
pub const SIL_OPTS: &[OptField] = &[
    opt("r", Ty::Num),
    opt("outline", Ty::Num),
    opt("inset", Ty::Bool),
    opt("dash", Ty::Num),
    opt("gap", Ty::Num),
];
pub const SHAD_OPTS: &[OptField] = &[
    opt("shape", Ty::Enum(OUTLINE)),
    opt("r", Ty::Num),
    opt("dx", Ty::Num),
    opt("dy", Ty::Num),
    opt("blur", Ty::Num),
    opt("cutout", Ty::Bool),
    opt("inside", Ty::Bool),
];
/// What `draw.follow` ties the open scope to (`MDL1.md` §3.9): a key's press, whether the bar offers words or how near a
/// touch is (`Driver::NAMES`), a puppet of the theme, a rope, a span of a press (`Phase::NAMES`), how often a word was
/// picked, or the words chosen since the last new line.
pub const FOLLOW: &[&str] = &["press", "tap", "hold", "lift", "typing", "near", "part", "knot", "rope", "down", "up", "again", "count", "picks"];
pub const FOLLOW_OPTS: &[OptField] = &[
    opt("alpha", Ty::Vec2),
    opt("from", Ty::Vec2),
    opt("to", Ty::Vec2),
    opt("over", Ty::Vec2),
    opt("shift", Ty::Vec2),
    opt("pivot", Ty::Vec2),
    opt("finger", Ty::Vec2),
    opt("delay", Ty::Num),
    opt("enter", Ty::Num),
    opt("leave", Ty::Num),
    // `near`: how far a touch shines, in pt.
    opt("reach", Ty::Num),
    opt("turn", Ty::Vec2),
    opt("hinge", Ty::Vec2),
    opt("flip", Ty::Num),
    // `part`: which puppet it belongs to (0 unless said), the channel that turns, lifts or stretches it, and by how much for one unit.
    opt("puppet", Ty::Num),
    opt("rise", Ty::Vec2),
    opt("swell", Ty::Vec2),
    opt("slide", Ty::Vec2),
    opt("widen", Ty::Vec2),
    // `part`: the state it shows in; `picks`: which one it is, from 1.
    opt("state", Ty::Num),
    // `down`, `up`, `again`, `count`: from when to when, in ms.
    opt("at", Ty::Vec2),
    // `count`: bit `((picks + add) / div) % turn` of `mask`.
    opt("add", Ty::Num),
    opt("div", Ty::Num),
    opt("turns", Ty::Num),
    opt("mask", Ty::Num),
    // It shows only while channel `by` is in this range.
    opt("within", Ty::Vec2),
    opt("by", Ty::Num),
    // `knot`: end 0 or 1 of rope `rope` is tied at `pivot`. `rope`: piece `piece` of `of` along it; `slack` is its
    // length, `floor` where it lies down, `weight` (pt/s²) and `swing` (ms to half a swing) how it moves, `tight` the puppet
    // and channel that pull it straight.
    opt("rope", Ty::Num),
    opt("end", Ty::Num),
    opt("piece", Ty::Num),
    opt("of", Ty::Num),
    opt("slack", Ty::Num),
    opt("floor", Ty::Num),
    opt("weight", Ty::Num),
    opt("swing", Ty::Num),
    opt("tight", Ty::Vec2),
];
/// `thisKey.name`: the keys a theme may tell apart. Never a letter: some labels are made from what was typed.
pub const KEY_NAME: &[&str] = &["other", "space", "return", "shift", "shiftOn", "capsLock", "delete", "home", "tab", "tabOn", "word", "wordOn", "panel"];
pub const BACK_OPTS: &[OptField] = &[
    opt("shape", Ty::Enum(OUTLINE)),
    opt("r", Ty::Num),
    opt("blur", Ty::Num),
    opt("vivid", Ty::Bool),
];
pub const RUN_OPTS: &[OptField] = &[
    opt("size", Ty::Num),
    opt("color", Ty::Color),
    opt("halo", Ty::Color),
    opt("pixel", Ty::Bool),
    opt("weight", Ty::Enum(WEIGHT)),
];
pub const PIX_OPTS: &[OptField] = &[opt("scale", Ty::Num), opt("halo", Ty::Color)];
pub const SHADE_OPTS: &[OptField] = &[opt("shape", Ty::Enum(OUTLINE)), opt("r", Ty::Num), opt("tint", Ty::Color), opt("data", Ty::Vec4)];
pub const BEZ_OPTS: &[OptField] = &[opt("c2", Ty::Vec2), opt("width", Ty::Num)];
pub const AMB_OPTS: &[OptField] = &[
    opt("speed", Ty::Num),
    opt("amp", Ty::Num),
    opt("phase", Ty::Num),
    opt("bind", Ty::Enum(AMBIENT_BIND)),
    opt("react", Ty::Num),
    opt("px", Ty::Num),
    opt("py", Ty::Num),
];
// G-07: `draw.particles` (CANVAS.md §8.12). A sprite shape is the
// bare name of a top-level `sprite` instead.
pub const PARTICLE_SHAPE: &[&str] = &["circle", "square"];
pub const PARTICLE_OPTS: &[OptField] = &[
    opt("shape", Ty::ParticleShape),
    opt("color", Ty::Color),
    opt("to", Ty::Color),
    opt("blend", Ty::Enum(BLEND_MODE)),
];

// G-13: `particles.emit` draws speed, angle, life and size from
// `[x, y]` ranges; `particles.step` integrates over `time.dt`.
pub const EMIT_OPTS: &[OptField] =
    &[opt("speed", Ty::Vec2), opt("angle", Ty::Vec2), opt("life", Ty::Vec2), opt("size", Ty::Vec2)];
pub const STEP_OPTS: &[OptField] = &[opt("gravity", Ty::Vec2), opt("drag", Ty::Num)];

/// `TextOpts`
pub const TEXT_OPTS: &[OptField] = &[
    opt("size", Ty::Num),
    opt("color", Ty::Color),
    opt("align", Ty::Enum(ALIGN)),
    opt("baseline", Ty::Enum(BASELINE)),
    opt("weight", Ty::Enum(WEIGHT)),
];
pub const LINE_OPTS: &[OptField] = &[opt("width", Ty::Num)];
pub const SPRITE_OPTS: &[OptField] = &[opt("scale", Ty::Num), opt("rot", Ty::Num), opt("flipX", Ty::Bool)];
pub const CAT_OPTS: &[OptField] = &[opt("rot", Ty::Num), opt("flipX", Ty::Bool)];
/// `draw.zjCat` / `draw.zjStamp` (CANVAS-LIMITS G-4, G-5): the 字景 pixel art, its names in
/// wire order (`crate::zj`).
pub const ZJ_POSE: &[&str] = crate::zj::POSES;
pub const ZJ_FACE: &[&str] = crate::zj::FACES;
pub const ZJ_STAMP: &[&str] = crate::zj::STAMPS;
pub const ZJ_POOL: &[&str] = crate::zj::POOL_NAMES;
/// `draw.glyphRow` (CANVAS-LIMITS G-2).
pub const GLYPH_ROW_OPTS: &[OptField] = &[
    opt("step", Ty::Num),
    opt("size", Ty::Num),
    opt("color", Ty::Color),
    opt("halo", Ty::Color),
    opt("seed", Ty::Num),
    opt("jitter", Ty::Num),
];
pub const ZJ_CAT_OPTS: &[OptField] = &[
    opt("scale", Ty::Num),
    opt("rot", Ty::Num),
    opt("flipX", Ty::Bool),
    opt("suit", Ty::Bool),
    opt("ink", Ty::Color),
    opt("red", Ty::Color),
];
pub const ZJ_STAMP_OPTS: &[OptField] = &[
    opt("scale", Ty::Num),
    opt("rot", Ty::Num),
    opt("flipX", Ty::Bool),
    opt("ink", Ty::Color),
    opt("red", Ty::Color),
    opt("window", Ty::Color),
];
pub const CLOCK_OPTS: &[OptField] = &[
    opt("size", Ty::Num),
    opt("color", Ty::Color),
    opt("align", Ty::Enum(ALIGN)),
    opt("baseline", Ty::Enum(BASELINE)),
    opt("weight", Ty::Enum(WEIGHT)),
    opt("format", Ty::Enum(CLOCK_FORMAT)),
];
pub const TIMER_OPTS: &[OptField] = &[
    opt("until", Ty::Num),
    opt("size", Ty::Num),
    opt("color", Ty::Color),
    opt("align", Ty::Enum(ALIGN)),
    opt("baseline", Ty::Enum(BASELINE)),
    opt("weight", Ty::Enum(WEIGHT)),
];
pub const PROGRESS_OPTS: &[OptField] = &[opt("from", Ty::Num), opt("until", Ty::Num)];
pub const A11Y_OPTS: &[OptField] = &[opt("value", Ty::Num)];
pub const PLAY_OPTS: &[OptField] = &[opt("gain", Ty::Num)];
pub const NOTE_OPTS: &[OptField] = &[
    opt("scale", Ty::Enum(NOTE_SCALE)),
    opt("voice", Ty::Enum(NOTE_VOICE)),
    opt("octave", Ty::Num),
    opt("gain", Ty::Num),
];

/// Option fields that are a radius or a stroke width: a number literal there
/// on a `deco.*` host is `W-KIT-002` (§9.3).
pub const KIT_LENGTH_OPTIONS: [&str; 2] = ["outline", "width"];

/// The fields of the parameter of `on press(p)` and `on release(p)`.
pub const PAD_PAYLOAD: [&str; 7] = ["index", "row", "col", "id", "x", "y", "held"];

/// `draw.field` scenes (字景): the twelve shipped places of `meowpuut-glyph`
/// (index = `meowpuut_glyph::scenes::ALL`), then the website's ten. The order
/// is the wire order of the scene id; append only.
pub const FIELD_SCENE: &[&str] = &[
    "hills", "sea", "street", "bamboo", "snow", "moon", "fuji", "hong-kong", "volcano", "desert", "maple", "lunar",
    "estuary-scroll", "rift-valley", "dawn-ferry", "dusk-bridge", "rain-window", "winter-platform", "glyph-galaxy",
    "day-poster", "night-poster", "first-line",
];
/// `draw.field` type pools: the names of `meowpuut_glyph::pools::ORDER`, in its order.
pub const FIELD_POOL: &[&str] = &[
    "bopo", "pinyin", "hira", "kata", "dust", "rise", "fall", "flat", "grass", "leaf", "wave", "cloud", "star", "snow",
    "window", "rock", "stem", "blade", "pixel",
];
/// `draw.field` options. `cell` and `passes` are literals: they size the
/// static cell budget (`limits::FIELD_*`).
pub const FIELD_OPTS: &[OptField] = &[
    opt("cell", Ty::Num),
    opt("passes", Ty::Num),
    opt("pool", Ty::Enum(FIELD_POOL)),
    opt("speed", Ty::Num),
    opt("tone", Ty::Num),
    opt("seed", Ty::Num),
];

// --- G-08: `draw.path` enums & options (CANVAS.md §8.9) ---
pub const PATH_FILL: &[&str] = &["nonzero", "evenodd"];
pub const PATH_CAP: &[&str] = &["butt", "round", "square"];
pub const PATH_JOIN: &[&str] = &["miter", "round", "bevel"];
pub const PATH_OPTS: &[OptField] = &[
    opt("width", Ty::Num),
    opt("fill", Ty::Enum(PATH_FILL)),
    opt("cap", Ty::Enum(PATH_CAP)),
    opt("join", Ty::Enum(PATH_JOIN)),
    opt("miter", Ty::Num),
    opt("dash", Ty::Vec2),
    opt("to", Ty::Color),
    opt("angle", Ty::Num),
    opt("shadow", Ty::Color),
    opt("dx", Ty::Num),
    opt("dy", Ty::Num),
    opt("blur", Ty::Num),
    opt("inside", Ty::Bool),
    // `keyboard.theme`: draws nothing; the rest of the open scope shows only inside the path.
    opt("clip", Ty::Bool),
];

/// `draw.image` fit and sampling modes (`L§9.5`, `C§8.11`, `L§16.4b`).
pub const IMAGE_FIT: &[&str] = &["fill", "contain", "cover"];
pub const IMAGE_SAMPLING: &[&str] = &["linear", "nearest"];
/// `draw.image` options: `{fit, src, alpha, radius, sampling}`.
pub const IMAGE_OPTS: &[OptField] = &[
    opt("fit", Ty::Enum(IMAGE_FIT)),
    opt("src", Ty::Vec4),
    opt("alpha", Ty::Num),
    opt("radius", Ty::Num),
    opt("sampling", Ty::Enum(IMAGE_SAMPLING)),
];

// ---- G-10: Rich multi-line text (`CANVAS.md` §8.10) ----
pub const TEXT_BOX_ALIGN: &[&str] = &["left", "center", "right", "justify"];
pub const VALIGN: &[&str] = &["top", "middle", "bottom"];
pub const OVERFLOW: &[&str] = &["clip", "ellipsis"];

pub const TEXT_METRICS_OPTS: &[OptField] = &[
    opt("size", Ty::Num),
    opt("lineHeight", Ty::Num),
    opt("weight", Ty::Enum(WEIGHT)),
];

pub const TEXT_SPAN_OPTS: &[OptField] = &[
    opt("from", Ty::Num),
    opt("to", Ty::Num),
    opt("color", Ty::Color),
    opt("weight", Ty::Enum(WEIGHT)),
    opt("italic", Ty::Bool),
    opt("underline", Ty::Bool),
    opt("strike", Ty::Bool),
];

pub const TEXT_BOX_OPTS: &[OptField] = &[
    opt("size", Ty::Num),
    opt("lineHeight", Ty::Num),
    opt("color", Ty::Color),
    opt("weight", Ty::Enum(WEIGHT)),
    opt("align", Ty::Enum(TEXT_BOX_ALIGN)),
    opt("valign", Ty::Enum(VALIGN)),
    opt("overflow", Ty::Enum(OVERFLOW)),
    opt("maxLines", Ty::Num),
    opt("spans", Ty::TextSpans),
];

// --- G-16: sfx.synth (CANVAS.md §9.2) ---
pub const SYNTH_WAVE: &[&str] = &["sine", "triangle", "square", "saw", "noise"];
pub const SYNTH_FILTER: &[&str] = &["low", "band", "high"];
pub const SYNTH_PATCH: &[OptField] = &[
    opt("wave", Ty::Enum(SYNTH_WAVE)),
    opt("freq", Ty::Num),
    opt("to", Ty::Num),
    opt("attack", Ty::Num),
    opt("decay", Ty::Num),
    opt("sustain", Ty::Num),
    opt("hold", Ty::Num),
    opt("release", Ty::Num),
    opt("gain", Ty::Num),
    opt("cutoff", Ty::Num),
    opt("vibrato", Ty::Vec2),
    // CANVAS-LIMITS G-7.
    opt("filter", Ty::Enum(SYNTH_FILTER)),
    opt("q", Ty::Num),
    opt("noise", Ty::Num),
    opt("noiseBand", Ty::Vec2),
    opt("noiseDecay", Ty::Num),
];
pub const SYNTH_OPTS: &[OptField] = &[opt("pitch", Ty::Num), opt("gain", Ty::Num)];
/// `haptic.level(strength, {sharp})` options (CANVAS-LIMITS G-8).
pub const HAPTIC_LEVEL_OPTS: &[OptField] = &[opt("sharp", Ty::Num)];
