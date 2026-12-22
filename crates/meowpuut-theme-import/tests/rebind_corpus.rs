//! A Studio edit rewrites only the line it changed. Until 1.6.2 a rebind wrote every block the migration has from
//! theme.json, so any edit on some `@meow` themes rewrote lines the user never touched (`glass: flat balanced` became
//! `capsule balanced`, `type { font: serif }` became `family: pixel`, `cats: perched pixel` moved and changed), dropped
//! comment lines and added `effects` and `layout` blocks the theme never had.
//!
//! The corpus: the three treasures as each app ships them today and as an earlier version shipped them, the serif
//! pixel theme the 1.6.2 verifier imported, and every built-in `@meow` skin.

use meowpuut_script::ast::{DeclBody, DeclNode, ItemKind};
use meowpuut_script::theme_keys::line_key;
use meowpuut_theme_import::import_theme;
use meowpuut_theme_import::media::MediaFiles;
use meowpuut_theme_import::rebind::{rebind_edited_theme_noting, rebind_edited_theme_with_media};
use serde_json::{json, Value};

const CORPUS: [(&str, &str); 14] = [
    ("daydream_pool.ios", include_str!("rebind_corpus/daydream_pool.ios.meow")),
    ("daydream_pool.android", include_str!("rebind_corpus/daydream_pool.android.meow")),
    ("daydream_pool.shipped", include_str!("rebind_corpus/daydream_pool.shipped.meow")),
    ("daydream_pool.core", include_str!("../../meowpuut-kdl/tests/fixtures/treasure/daydream_pool.meow")),
    ("rain_pond", include_str!("../../../skins/showcase/rain_pond.meow")),
    ("rain_pond.shipped", include_str!("rebind_corpus/rain_pond.shipped.meow")),
    ("starlit_aurora.ios", include_str!("rebind_corpus/starlit_aurora.ios.meow")),
    ("starlit_aurora.android", include_str!("rebind_corpus/starlit_aurora.android.meow")),
    ("starlit_aurora.shipped", include_str!("rebind_corpus/starlit_aurora.shipped.meow")),
    ("serif_pixel", include_str!("rebind_corpus/serif_pixel.meow")),
    ("current", include_str!("../../../skins/builtin/current.meow")),
    ("classic", include_str!("../../../skins/builtin/classic.meow")),
    ("pixel", include_str!("../../../skins/builtin/pixel.meow")),
    ("centenary", include_str!("../../../skins/builtin/centenary.meow")),
];

/// `glyph` draws 字景 from its own program; it is in the corpus too.
const GLYPH: (&str, &str) = ("glyph", include_str!("../../../skins/builtin/glyph.meow"));

fn corpus() -> impl Iterator<Item = (&'static str, &'static str)> {
    CORPUS.into_iter().chain([GLYPH])
}

/// The theme.json the Studio holds for `src`: the import's.
fn theme_of(name: &str, src: &str) -> Value {
    let imported = import_theme(src.as_bytes(), &[]);
    assert!(imported.ok, "{name}: {:?}", imported.diagnostics);
    serde_json::from_str(imported.theme_json.as_deref().expect("theme_json")).expect("parses")
}

/// One unit of a source as the parser reads it: each line of a declarative block, by block and key; every other item
/// whole; the header; and the comment lines, which the parser does not keep (compared as text).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Unit {
    block: String,
    key: String,
    text: String,
}

fn units(src: &str) -> Vec<Unit> {
    let parsed = meowpuut_script::parse(src);
    assert!(!parsed.report.has_errors(), "parses:\n{src}");
    let file = parsed.file.expect("a file");
    let mut out = vec![Unit { block: "@header".into(), key: String::new(), text: file.header.span.slice(src).trim().into() }];
    for item in &file.items {
        match &item.kind {
            ItemKind::Decl(b) => {
                let DeclBody::Lines(nodes) = &b.body else {
                    out.push(Unit { block: b.name.node.canonical().into(), key: String::new(), text: item.span.slice(src).into() });
                    continue;
                };
                for node in nodes {
                    let text = match node {
                        DeclNode::Line(l) => l.span.slice(src),
                        DeclNode::For(g) => g.span.slice(src),
                        DeclNode::If(g) => g.span.slice(src),
                        DeclNode::Use(u) => u.span.slice(src),
                    }
                    .trim();
                    let mut key = line_key(text).to_string();
                    if matches!(key.as_str(), "override" | "artisan") {
                        key = format!("{key} {}", text.split_whitespace().nth(1).unwrap_or(""));
                    }
                    out.push(Unit { block: b.name.node.canonical().into(), key, text: text.into() });
                }
            }
            _ => out.push(Unit { block: "@item".into(), key: String::new(), text: item.span.slice(src).trim().into() }),
        }
    }
    for line in src.lines().map(str::trim).filter(|l| l.starts_with("//")) {
        out.push(Unit { block: "@comment".into(), key: String::new(), text: line.into() });
    }
    out.sort();
    out
}

/// What is in `a` and not in `b`, counted.
fn minus(a: &[Unit], b: &[Unit]) -> Vec<Unit> {
    let mut rest = b.to_vec();
    a.iter()
        .filter(|u| match rest.iter().position(|r| r == *u) {
            Some(i) => {
                rest.remove(i);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

#[test]
fn a_rebind_with_the_theme_json_unchanged_returns_the_source_as_written() {
    for (name, src) in corpus() {
        let theme = serde_json::to_vec(&theme_of(name, src)).unwrap();
        let r = rebind_edited_theme_noting(&theme, src.as_bytes()).unwrap_or_else(|| panic!("{name}: rebinds"));
        assert_eq!(r.source, src, "{name}");
        assert!(r.redrawn.is_empty(), "{name}: {:?}", r.redrawn);
        let m = rebind_edited_theme_with_media(&theme, src.as_bytes(), &MediaFiles::new()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(m.source, src, "{name}: with the host's media");
    }
}

/// One Studio edit: the theme.json field it sets, and the block and key of the one line it changes.
struct EditCase {
    what: &'static str,
    pointer: &'static str,
    block: &'static str,
    key: &'static str,
    value: fn(&Value) -> Value,
}

fn nudged_hex(v: &Value) -> Value {
    let hex = v.as_str().expect("a colour");
    let n = u32::from_str_radix(&hex[1..7], 16).expect("hex");
    json!(format!("#{:06X}", n ^ 1))
}

const EDITS: [EditCase; 8] = [
    EditCase { what: "a key colour", pointer: "/palette/light/keyChar", block: "palette light", key: "keys", value: nudged_hex },
    EditCase { what: "a dark bar colour", pointer: "/palette/dark/barBg", block: "palette dark", key: "bar", value: nudged_hex },
    EditCase { what: "the cats' size", pointer: "/assets/cats/scale", block: "effects", key: "cats", value: |v| json!(if v.as_f64() == Some(1.1) { 1.2 } else { 1.1 }) },
    EditCase { what: "the key corner", pointer: "/keycap/cornerRadius", block: "keycap", key: "style", value: |v| json!(v.as_f64().unwrap_or(8.0) + 1.0) },
    EditCase {
        what: "the glass strength",
        pointer: "/surface/glassStrength",
        block: "surface",
        key: "glass",
        value: |v| json!(if v.as_str() == Some("vivid") { "soft" } else { "vivid" }),
    },
    EditCase { what: "the key type size", pointer: "/typography/keyScale", block: "type", key: "scale", value: |v| json!(if v.as_f64() == Some(1.1) { 1.2 } else { 1.1 }) },
    EditCase { what: "the bottom row", pointer: "/layout/bottomRow", block: "layout", key: "row", value: |_| json!(["symbols", "toggleLang", "comma", "space", "period", "return"]) },
    EditCase { what: "the key balloons", pointer: "/effects/keyPopups", block: "effects", key: "popups", value: |v| json!(!v.as_bool().unwrap_or(true)) },
];

#[test]
fn one_studio_edit_rewrites_only_its_line() {
    for (name, src) in corpus() {
        let before = units(src);
        for e in &EDITS {
            let mut theme = theme_of(name, src);
            let old = theme.pointer(e.pointer).cloned().unwrap_or(Value::Null);
            let new = (e.value)(&old);
            let Some(field) = theme.pointer_mut(e.pointer) else {
                // A theme without cats has no cats to size.
                assert_eq!(e.pointer, "/assets/cats/scale", "{name}: no {}", e.pointer);
                continue;
            };
            *field = new.clone();
            let r = rebind_edited_theme_noting(&serde_json::to_vec(&theme).unwrap(), src.as_bytes())
                .unwrap_or_else(|| panic!("{name}: {} rebinds", e.what));
            // The edit reaches the theme.
            let back = theme_of(name, &r.source);
            assert_eq!(back.pointer(e.pointer), Some(&new), "{name}: {}\n{}", e.what, r.source);
            // And nothing else changed: the lines that went and came are the edited block's lines of that key.
            let after = units(&r.source);
            let (gone, came) = (minus(&before, &after), minus(&after, &before));
            assert!(!gone.is_empty() || !came.is_empty(), "{name}: {} changed nothing", e.what);
            for u in gone.iter().chain(&came) {
                assert!(u.block == e.block && u.key == e.key, "{name}: {} touched {u:?}\ngone {gone:?}\ncame {came:?}\n{}", e.what, r.source);
            }
        }
    }
}

/// The 1.6.2 verifier's case: a motion background picked on a theme with a program adds its line and nothing else.
#[test]
fn a_picked_motion_background_adds_its_line_and_nothing_else() {
    let files = MediaFiles::from([("bg_motion.gif".to_string(), meowpuut_theme_import::media::MediaFile { sha256: [0xA1; 32], px: (160, 100) })]);
    for (name, src) in corpus() {
        let mut theme = theme_of(name, src);
        theme["assets"]["motionBg"] = json!({ "file": "bg_motion.gif", "kind": "gif", "scrimOpacity": 0.25 });
        let r = rebind_edited_theme_with_media(&serde_json::to_vec(&theme).unwrap(), src.as_bytes(), &files).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let (before, after) = (units(src), units(&r.source));
        assert!(minus(&before, &after).is_empty(), "{name}: {:?}", minus(&before, &after));
        let came = minus(&after, &before);
        assert_eq!(came.len(), 1, "{name}: {came:?}");
        assert_eq!((came[0].block.as_str(), came[0].key.as_str()), ("surface", "motionBg"), "{name}");
        // Taken out again, the program is the one written before.
        assert_eq!(meowpuut_theme_import::media::without_media(&r.source).as_deref(), Some(src), "{name}");
    }
}

/// `type { font: … }` sets the family, weight, case and sizes on one line: a size edit comes after it and wins, and the
/// family theme.json cannot say on a pixel deck (serif) stays.
#[test]
fn a_size_edit_keeps_the_font_line_it_overrides() {
    let (_, src) = CORPUS.into_iter().find(|(n, _)| *n == "serif_pixel").expect("in the corpus");
    let mut theme = theme_of("serif", src);
    theme["typography"]["keyScale"] = json!(1.1);
    let r = rebind_edited_theme_noting(&serde_json::to_vec(&theme).unwrap(), src.as_bytes()).expect("rebinds");
    assert!(r.source.contains("type {\n  font: serif\n  scale: 1.1 / 1 / 1\n}"), "{}", r.source);
    assert!(r.source.contains("glass: flat balanced") && r.source.contains("cats: perched pixel"), "{}", r.source);
    assert!(!r.source.contains("effects {") && !r.source.contains("layout {"), "{}", r.source);
}

/// A line the edit changes keeps what theme.json has no field for: the bare cat art, the pressed key colour, the slot
/// of a part the edit left alone.
#[test]
fn an_edited_line_keeps_the_words_theme_json_cannot_say() {
    let (_, src) = CORPUS.into_iter().find(|(n, _)| *n == "serif_pixel").expect("in the corpus");
    let mut theme = theme_of("serif", src);
    theme["palette"]["light"]["keyChar"] = json!("#FAF5FE");
    theme["keycap"]["cornerRadius"] = json!(2.0);
    let r = rebind_edited_theme_noting(&serde_json::to_vec(&theme).unwrap(), src.as_bytes()).expect("rebinds");
    for line in [
        "  keys: #FAF5FE util #EBDEF5 text #2B1F42 border #614D82 accent ${accent_l} pressed #DCCCED\n",
        "  style: shape stepped rim none profile flat r 2 opacity 100% shadow 0% border 1pt press stepped\n",
    ] {
        assert!(r.source.contains(line), "{line}\n{}", r.source);
    }
    let (_, src) = CORPUS.into_iter().find(|(n, _)| *n == "daydream_pool.android").expect("in the corpus");
    let mut theme = theme_of("daydream", src);
    theme["assets"]["cats"]["scale"] = json!(1.1);
    let r = rebind_edited_theme_noting(&serde_json::to_vec(&theme).unwrap(), src.as_bytes()).expect("rebinds");
    assert_eq!(r.source, src.replace("cats: perched sculpted\n", "cats: perched sculpted scale 1.1\n"));
}

/// With only `palette light`, the dark scheme is the light one: an edit of one scheme writes the other out, so it stays
/// in the scheme it was made in, and the rest of the block stays as written.
#[test]
fn an_edit_of_a_light_only_palette_leaves_the_dark_scheme_alone() {
    let src = "@meow 8.0 for keyboard.theme\n\npalette light {\n  // mine\n  bar: #1D4132 ink #FAF4E8 / #B9C8BF\n  keys: #F7F1E4 util #CFE3D7 text #1B2922 border #C9B996 accent #C9A14A\n}\n";
    for scheme in ["light", "dark"] {
        let mut theme = theme_of("light only", src);
        theme["palette"][scheme]["barBg"] = json!("#1D4133");
        let r = rebind_edited_theme_noting(&serde_json::to_vec(&theme).unwrap(), src.as_bytes()).expect("rebinds");
        assert_eq!(theme_of("light only", &r.source)["palette"], theme["palette"], "{scheme}: {}", r.source);
        assert!(r.source.contains("palette light {\n  // mine\n  bar: "), "{scheme}: {}", r.source);
    }
}

/// Without a `pill` line the pill is the accent. An edit of the accent alone keeps the pill it had, in a line of its
/// own, and the block is not written over: its comments stay.
#[test]
fn an_accent_edit_of_a_palette_without_a_pill_keeps_the_block() {
    let src = "@meow 8.0 for keyboard.theme\n\npalette dark {\n  bar: #14261E ink #FAF4E8 / #B9C8BF\n}\n\npalette light {\n  // mine\n  bar: #1D4132 ink #FAF4E8 / #B9C8BF // the pond\n  keys: #F7F1E4 util #CFE3D7 text #1B2922 border #C9B996 accent #3E6B68\n  // end\n}\n";
    let mut theme = theme_of("no pill", src);
    theme["palette"]["light"]["accent"] = json!("#2F5552");
    let r = rebind_edited_theme_noting(&serde_json::to_vec(&theme).unwrap(), src.as_bytes()).expect("rebinds");
    assert_eq!(r.source, src.replace("accent #3E6B68\n  // end\n", "accent #2F5552\n  // end\n  pill: #3E6B68 -> #3E6B68 text #FFFFFF\n"));
}
