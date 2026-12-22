//! The one table of `keyboard.theme` block keys and what the keyboard draw
//! list (`MDL1`, built by `meowpuut-kdl`) does with each. The website's
//! verifier ([`crate::site::verify`]) and the KDL builder both read it: a key
//! missing here is `E-KDL-001` in both, a key the draw list cannot show yet
//! is `W-KDL-002` in both, so a theme the site accepts is one the apps build.

use crate::ast::{BlockName, DeclBlock, DeclBody, DeclNode, DeclSegment, File, ItemKind};
use crate::diag::{Code, Diagnostic, Sink};

/// What the keyboard draw-list builder does with one key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kdl {
    /// Lowered to `MDL1` ops.
    Draw,
    /// Read by the keyboard host, never drawn; the text says what reads it.
    Host(&'static str),
    /// Valid Mew with no `MDL1` representation yet (`W-KDL-002`); the text
    /// says why.
    Later(&'static str),
}

/// The THM1 section a key's value is compiled into (`docs/mew/THM.md` §5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thm {
    /// The baked `ThemeModel` (colours, materials, keys, effects, views).
    Modl,
    /// The layout.
    Layo,
    /// Sounds and haptics.
    Feel,
    /// The shader library.
    Shdr,
}

/// One key of a keyed block.
#[derive(Clone, Copy, Debug)]
pub struct ThemeKey {
    pub key: &'static str,
    pub kdl: Kdl,
    pub thm: Thm,
}

const fn draw(key: &'static str) -> ThemeKey {
    ThemeKey { key, kdl: Kdl::Draw, thm: Thm::Modl }
}

// Every key is drawn after C7a + C7b; kept as the table's Later constructor for keys still in flight.
#[allow(dead_code)]
const fn undrawn(key: &'static str, why: &'static str) -> ThemeKey {
    ThemeKey { key, kdl: Kdl::Later(why), thm: Thm::Modl }
}

const fn layout(key: &'static str) -> ThemeKey {
    ThemeKey { key, kdl: Kdl::Host("the host lays out the keys and passes their rects in"), thm: Thm::Layo }
}

const PALETTE: &[ThemeKey] = &[draw("deck"), draw("bar"), draw("pill"), draw("keys"), draw("accent"), draw("wash")];

const SURFACE: &[ThemeKey] = &[
    draw("material"),
    draw("glass"),
    draw("barStyle"),
    draw("barGlass"),
    draw("deckCorner"),
    draw("deckRadius"),
    draw("shader"),
    draw("deckShaderLayer"),
    draw("overlayLayer"),
    draw("cats"),
    draw("glyphScene"),
    draw("depth"),
    draw("seam"),
    draw("circadian"),
    draw("leftEnd"),
    draw("rightEnd"),
    draw("spaceMark"),
    draw("motionBg"),
    draw("chevron"),
    draw("plate"),
];

const KEYCAP: &[ThemeKey] = &[
    draw("style"),
    draw("sculpt"),
    draw("legend"),
    draw("space"),
    draw("return"),
    draw("hallmark"),
    draw("popup"),
    draw("override"),
    draw("artisan"),
    draw("spatial"),
    draw("touch"),
];

const EFFECTS: &[ThemeKey] = &[
    draw("kinematics"),
    draw("pressEffect"),
    draw("press"),
    draw("keyLight"),
    draw("triggers"),
    draw("particles"),
    draw("cats"),
    draw("popups"),
    ThemeKey { key: "sound", kdl: Kdl::Host("the keyboard host plays key sounds"), thm: Thm::Feel },
    draw("scene"),
];

const TYPE: &[ThemeKey] = &[draw("font"), draw("family"), draw("weight"), draw("case"), draw("scale")];

const LAYOUT: &[ThemeKey] = &[
    layout("metrics"),
    layout("row"),
    layout("marks"),
    // LAYOUT.md v2 (C4a/C4l): the solver reads these from the theme's `LAYO` section.
    layout_rule("deck"),
    layout_rule("pitch"),
    layout_rule("gap"),
    layout_rule("margin"),
    layout_rule("stagger"),
    layout_rule("shape"),
    layout_rule("hit"),
    layout_rule("legend"),
    layout_rule("balloon"),
    layout_rule("height"),
    layout_rule("key"),
    layout_rule("place"),
    layout_rule("bar"),
    layout_rule("cells"),
    layout_rule("cell"),
    layout_rule("chevron"),
    layout_rule("idle"),
    layout_rule("cat"),
    layout_rule("pad"),
    layout_rule("for"),
    // The `}` line that closes a `for <form> { … }` scope.
    layout_rule("}"),
];

const fn layout_rule(key: &'static str) -> ThemeKey {
    ThemeKey { key, kdl: Kdl::Host("the layout solver reads it from the theme's LAYO section"), thm: Thm::Layo }
}

/// The keys of a keyed block; empty for the list and shader blocks.
pub fn keys(block: BlockName) -> &'static [ThemeKey] {
    match block {
        BlockName::Palette | BlockName::PaletteLight | BlockName::PaletteDark => PALETTE,
        BlockName::Surface => SURFACE,
        BlockName::Keycap => KEYCAP,
        BlockName::Effects => EFFECTS,
        BlockName::Type => TYPE,
        BlockName::Layout => LAYOUT,
        BlockName::Feel => crate::theme_feel::FEEL,
        BlockName::Hint => crate::theme_feel::HINT,
        BlockName::Env => crate::theme_feel::ENV,
        BlockName::Layers | BlockName::Motifs | BlockName::Rigs | BlockName::DeckShader | BlockName::CapShader => &[],
    }
}

/// What the builder does with a whole list or shader block (its lines have
/// no key); `None` for a keyed block.
pub const fn list_block(block: BlockName) -> Option<Kdl> {
    match block {
        BlockName::DeckShader | BlockName::CapShader => Some(Kdl::Draw),
        BlockName::Motifs => Some(Kdl::Draw),
        BlockName::Layers => Some(Kdl::Draw),
        BlockName::Rigs => Some(Kdl::Draw),
        _ => None,
    }
}

/// The first words of the `rigs` lines that describe the theme's puppet (`MDL1.md` §3.9) rather than a mechanical rig.
pub const PUPPET_LINES: [&str; 4] = ["puppet", "moment", "clip", "on"];

/// Classifies one `rigs` line by `(kind, bind)` (`bind` defaults to `"tapCount"`).
/// `None` when either `kind` or `bind` is unknown.
pub fn rig_kdl(kind: &str, bind: &str) -> Option<Kdl> {
    if !matches!(bind, "tapCount" | "wpm" | "lastKeyXY" | "combo" | "tapPulse" | "time") {
        return None;
    }
    match (kind, bind) {
        ("tapeReel" | "turntable" | "orbitRing" | "pendulum" | "searchlight" | "piston" | "gaugeDial", _) => Some(Kdl::Draw),
        ("eqBars", _) => Some(Kdl::Draw),
        _ => None,
    }
}

/// Classifies one `effects { scene: <kind> }` value. `None` when `kind` is unknown.
pub fn scene_kdl(kind: &str) -> Option<Kdl> {
    match kind {
        "none" | "clockwork" | "snowfall" | "waterPond" | "inkWash" | "typewriterRig" => Some(Kdl::Draw),
        "constellation" => Some(Kdl::Later(
            "effects scene constellation: polyline connecting recent key hit positions is intentionally omitted for privacy (would reveal typed key locations); rotating astrolabe and static constellation are drawn",
        )),
        _ => None,
    }
}

/// The THM1 section a whole list or shader block is compiled into; `None` for a keyed block (its keys say).
pub const fn list_block_thm(block: BlockName) -> Option<Thm> {
    match block {
        BlockName::DeckShader | BlockName::CapShader => Some(Thm::Shdr),
        BlockName::Motifs | BlockName::Layers | BlockName::Rigs => Some(Thm::Modl),
        _ => None,
    }
}

/// Where one `theme.json` (schema 2, the `@meow <=6.0` install format) field goes in Mew, for the adapter that
/// migrates installed themes (`meowpuut-theme-import::migrate`, PLAN §4 C2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Legacy {
    /// A line of a keyed block: `lookup(block, key)` classifies it.
    Key(BlockName, &'static str),
    /// A whole list block (`layers`, `motifs`, `rigs`).
    List(BlockName),
    /// The source header (`@meow 8.0 base …`).
    Header,
    /// A legacy C shader, translated to a Mew `fn` bound with `use` in this block.
    ShaderFn(BlockName),
    /// No Mew construct carries it yet; the text says why and which package adds one.
    NotCarried(&'static str),
    /// Core computes it from other fields (the text says how); the source states nothing.
    Derived(&'static str),
    /// A binary asset that lives beside the source (THM `ASST`), handed to the compile as an input rather than written
    /// in Mew; the text says what draws it.
    Beside(&'static str),
}

const STAGE: &str = "the 7.0 stage draft is withdrawn (LANGUAGE §2.4); 8.0 has no stage";

/// Every `theme.json` field by path; `*` is any one segment (a palette mode, an override target, a list index).
/// A path is classified by its longest entry: `assets.cats.sprites` overrides `assets.cats`.
pub const LEGACY_JSON: &[(&str, Legacy)] = &[
    ("meta.schema", Legacy::Header),
    ("meta.base", Legacy::Header),
    ("meta.id", Legacy::NotCarried("the install record keeps it; a keyboard theme has no metadata block")),
    ("meta.name", Legacy::NotCarried("the install record keeps it; a keyboard theme has no metadata block")),
    ("meta.author", Legacy::NotCarried("the install record keeps it; a keyboard theme has no metadata block")),
    ("surface.material", Legacy::Key(BlockName::Surface, "material")),
    ("surface.materialStrength", Legacy::Key(BlockName::Surface, "material")),
    ("surface.glassShape", Legacy::Key(BlockName::Surface, "glass")),
    ("surface.glassStrength", Legacy::Key(BlockName::Surface, "glass")),
    ("surface.barStyle", Legacy::Key(BlockName::Surface, "barStyle")),
    ("surface.barOpacity", Legacy::Key(BlockName::Surface, "barGlass")),
    ("surface.barBorderWidth", Legacy::Key(BlockName::Surface, "barGlass")),
    ("surface.deckCorner", Legacy::Key(BlockName::Surface, "deckCorner")),
    ("surface.deckRadius", Legacy::Key(BlockName::Surface, "deckRadius")),
    ("surface.shader", Legacy::Key(BlockName::Surface, "shader")),
    ("surface.circadian", Legacy::Key(BlockName::Surface, "circadian")),
    ("surface.motifs", Legacy::List(BlockName::Motifs)),
    ("surface.layers", Legacy::List(BlockName::Layers)),
    ("surface.deckShader", Legacy::ShaderFn(BlockName::DeckShader)),
    ("surface.background", Legacy::Beside("the image goes in ASST with its scrim and blur as install inputs; drawn once the IMAGE slots land (PLAN §4 C5a)")),
    ("palette.*.deck", Legacy::Key(BlockName::Palette, "deck")),
    ("palette.*.deckAngle", Legacy::Key(BlockName::Palette, "deck")),
    ("palette.*.barBg", Legacy::Key(BlockName::Palette, "bar")),
    ("palette.*.ink", Legacy::Key(BlockName::Palette, "bar")),
    ("palette.*.inkSecondary", Legacy::Key(BlockName::Palette, "bar")),
    ("palette.*.pill", Legacy::Key(BlockName::Palette, "pill")),
    ("palette.*.pillText", Legacy::Key(BlockName::Palette, "pill")),
    ("palette.*.keyChar", Legacy::Key(BlockName::Palette, "keys")),
    ("palette.*.keyUtility", Legacy::Key(BlockName::Palette, "keys")),
    ("palette.*.keyText", Legacy::Key(BlockName::Palette, "keys")),
    ("palette.*.keyBorder", Legacy::Key(BlockName::Palette, "keys")),
    ("palette.*.accent", Legacy::Key(BlockName::Palette, "keys")),
    ("palette.*.contrastPill", Legacy::Derived("the install always derived it from the pill's bottom colour and the accent (B-07); Core derives it the same way when contrast is increased")),
    ("keycap.cornerRadius", Legacy::Key(BlockName::Keycap, "style")),
    ("keycap.opacity", Legacy::Key(BlockName::Keycap, "style")),
    ("keycap.shadow", Legacy::Key(BlockName::Keycap, "style")),
    ("keycap.borderWidth", Legacy::Key(BlockName::Keycap, "style")),
    ("keycap.pressStyle", Legacy::Key(BlockName::Keycap, "style")),
    ("keycap.shape", Legacy::Key(BlockName::Keycap, "style")),
    ("keycap.rim", Legacy::Key(BlockName::Keycap, "style")),
    ("keycap.profile", Legacy::Key(BlockName::Keycap, "style")),
    ("keycap.sculpt", Legacy::Key(BlockName::Keycap, "sculpt")),
    ("keycap.spatial", Legacy::Key(BlockName::Keycap, "spatial")),
    ("keycap.artisan", Legacy::Key(BlockName::Keycap, "artisan")),
    ("keycap.popup", Legacy::Key(BlockName::Keycap, "popup")),
    ("keycap.overrides", Legacy::Key(BlockName::Keycap, "override")),
    ("keycap.overrides.*.label", Legacy::NotCarried("per-key labels are user text, which the theme grammar leaves out; the install record keeps it")),
    ("keycap.capShader", Legacy::ShaderFn(BlockName::CapShader)),
    ("layout.keyHeightDelta", Legacy::Key(BlockName::Layout, "metrics")),
    ("layout.keyGap", Legacy::Key(BlockName::Layout, "metrics")),
    ("layout.rowGap", Legacy::Key(BlockName::Layout, "metrics")),
    ("layout.sideMargin", Legacy::Key(BlockName::Layout, "metrics")),
    ("layout.bottomOffset", Legacy::Key(BlockName::Layout, "metrics")),
    ("layout.bottomRow", Legacy::Key(BlockName::Layout, "row")),
    ("layout.quickMarks", Legacy::Key(BlockName::Layout, "marks")),
    ("layout.deckMode", Legacy::NotCarried(STAGE)),
    ("layout.stageRatio", Legacy::NotCarried(STAGE)),
    ("typography.fontFamily", Legacy::Key(BlockName::Type, "family")),
    ("typography.fontWeight", Legacy::Key(BlockName::Type, "weight")),
    ("typography.caseDisplay", Legacy::Key(BlockName::Type, "case")),
    ("typography.keyScale", Legacy::Key(BlockName::Type, "scale")),
    ("typography.utilityScale", Legacy::Key(BlockName::Type, "scale")),
    ("typography.candidateScale", Legacy::Key(BlockName::Type, "scale")),
    ("effects.keyPopups", Legacy::Key(BlockName::Effects, "popups")),
    ("effects.particles", Legacy::Key(BlockName::Effects, "particles")),
    ("effects.pressEffect", Legacy::Key(BlockName::Effects, "press")),
    ("effects.keyLight", Legacy::Key(BlockName::Effects, "keyLight")),
    ("effects.triggers", Legacy::Key(BlockName::Effects, "triggers")),
    ("effects.sound", Legacy::Key(BlockName::Effects, "sound")),
    ("effects.scene", Legacy::Key(BlockName::Effects, "scene")),
    ("effects.kinematics", Legacy::Key(BlockName::Effects, "kinematics")),
    ("effects.rigs", Legacy::List(BlockName::Rigs)),
    ("effects.stage", Legacy::NotCarried(STAGE)),
    ("assets.cats", Legacy::Key(BlockName::Effects, "cats")),
    ("assets.cats.sprites", Legacy::NotCarried("keyboard.theme has no custom cat sprite construct yet (PLAN §4 C10)")),
    ("assets.customShader", Legacy::ShaderFn(BlockName::DeckShader)),
    ("assets.spaceMark", Legacy::Key(BlockName::Surface, "spaceMark")),
    ("assets.leftEnd", Legacy::Key(BlockName::Surface, "leftEnd")),
    ("assets.rightEnd", Legacy::Key(BlockName::Surface, "rightEnd")),
    ("assets.keycapSkin", Legacy::Beside("the 9-slice image goes in ASST with its inset; drawn once the IMAGE slots land (PLAN §4 C5a)")),
    ("assets.font", Legacy::Beside("the app hands the font file to the THM compile (`ThmFont`): key legends and candidates are set in it (PLAN §4 C9)")),
    ("assets.motionBg", Legacy::Key(BlockName::Surface, "motionBg")),
    ("assets.sounds", Legacy::NotCarried("custom key sounds go to THM FEEL, which has no Mew source construct yet (PLAN §4 C8)")),
];

/// Where the `theme.json` field at `path` (dot-separated) goes; `None` for a field the schema does not have.
pub fn legacy(path: &str) -> Option<Legacy> {
    let segs: Vec<&str> = path.split('.').collect();
    LEGACY_JSON
        .iter()
        .filter(|(pattern, _)| {
            let pat: Vec<&str> = pattern.split('.').collect();
            pat.len() <= segs.len() && pat.iter().zip(&segs).all(|(p, s)| *p == "*" || p == s)
        })
        .max_by_key(|(pattern, _)| pattern.split('.').count())
        .map(|(_, l)| *l)
}

/// The key of one keyed-block line: the text before `:`, or the first word
/// of a line without one (`override space { … }`).
pub fn line_key(line: &str) -> &str {
    let line = line.trim_start();
    let word_end = line.find(char::is_whitespace).unwrap_or(line.len());
    let colon = line.find(':').unwrap_or(line.len());
    line[..word_end.min(colon)].trim_end()
}

/// What the builder does with `key` in `block`; `None` when the keyboard
/// does not know the key (`E-KDL-001`).
pub fn lookup(block: BlockName, key: &str) -> Option<Kdl> {
    keys(block).iter().find(|k| k.key == key).map(|k| k.kdl)
}

/// The site verifier's pass over a theme's blocks: `E-KDL-001` for a key the
/// keyboard does not know, `W-KDL-002` for a key or list block it does not
/// draw yet. Values are the builder's to judge (they may be slots here).
pub fn audit(file: &File, source: &str, sink: &mut Sink) {
    for item in &file.items {
        let ItemKind::Decl(block) = &item.kind else { continue };
        audit_block(block, source, sink);
    }
}

fn audit_block(block: &DeclBlock, source: &str, sink: &mut Sink) {
    let name = block.name.node;
    if let Some(kdl) = list_block(name) {
        if let Kdl::Later(why) = kdl {
            sink.push(later(block.name.span, name.canonical(), why));
            return;
        }
        if name == BlockName::Rigs {
            if let DeclBody::Lines(nodes) = &block.body {
                audit_rigs(nodes, source, sink);
            }
        }
        return;
    }
    let DeclBody::Lines(nodes) = &block.body else { return };
    for node in nodes {
        // Keyed blocks hold lines only (a generator there is `E-GEN-001`).
        let DeclNode::Line(line) = node else { continue };
        let Some(DeclSegment::Raw(head)) = line.segments.first() else { continue };
        let key = line_key(head.slice(source));
        match lookup(name, key) {
            Some(Kdl::Draw | Kdl::Host(_)) => {
                if name == BlockName::Effects && key == "scene" {
                    if let Some((_, rest)) = head.slice(source).split_once(':') {
                        if let Some(kind) = rest.split_whitespace().next() {
                            if let Some(Kdl::Later(why)) = scene_kdl(kind) {
                                sink.push(later(line.span, &format!("effects scene {kind}"), why));
                            }
                        }
                    }
                }
            }
            Some(Kdl::Later(why)) => {
                sink.push(later(line.span, &format!("{} {key}", name.canonical()), why));
            }
            None => {
                sink.push(
                    Diagnostic::new(Code::EKdl001, line.span, format!("the keyboard does not know `{key}` in `{}`", name.canonical()))
                        .expected(known(name)),
                );
            }
        }
    }
}

fn audit_rigs(nodes: &[DeclNode], source: &str, sink: &mut Sink) {
    for node in nodes {
        match node {
            DeclNode::Line(line) => {
                let mut words = Vec::new();
                for seg in &line.segments {
                    if let DeclSegment::Raw(span) = seg {
                        words.extend(span.slice(source).split_whitespace());
                    }
                }
                let Some(&kind) = words.first() else { continue };
                let bind = words
                    .iter()
                    .position(|&w| w == "bind")
                    .and_then(|i| words.get(i + 1).copied())
                    .unwrap_or("tapCount");
                if let Some(Kdl::Later(why)) = rig_kdl(kind, bind) {
                    sink.push(later(line.span, &format!("rigs {kind} bind {bind}"), why));
                }
            }
            DeclNode::For(f) => audit_rigs(&f.body, source, sink),
            DeclNode::If(g) => audit_rigs(&g.body, source, sink),
            DeclNode::Use(_) => {}
        }
    }
}

fn later(span: crate::span::Span, what: &str, why: &str) -> Diagnostic {
    Diagnostic::new(Code::WKdl002, span, format!("the keyboard draw list does not draw `{what}` yet: {why}"))
}

fn known(block: BlockName) -> String {
    let names: Vec<String> = keys(block).iter().map(|k| format!("`{}`", k.key)).collect();
    format!("one of {}", names.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_legacy_field_lands_on_a_construct_the_keyboard_knows() {
        for (path, to) in LEGACY_JSON {
            match *to {
                Legacy::Key(block, key) => assert!(lookup(block, key).is_some(), "{path}: `{key}` is not a `{}` key", block.canonical()),
                Legacy::List(block) => assert!(list_block(block).is_some() && list_block_thm(block).is_some(), "{path}"),
                Legacy::ShaderFn(block) => assert_eq!(list_block_thm(block), Some(Thm::Shdr), "{path}"),
                Legacy::Header => assert!(path.starts_with("meta."), "{path}"),
                Legacy::NotCarried(why) | Legacy::Derived(why) | Legacy::Beside(why) => assert!(!why.is_empty(), "{path}"),
            }
        }
    }

    #[test]
    fn every_block_and_key_has_a_thm_section() {
        let blocks = [
            BlockName::Surface, BlockName::PaletteLight, BlockName::PaletteDark, BlockName::Palette, BlockName::Keycap,
            BlockName::Layers, BlockName::Motifs, BlockName::DeckShader, BlockName::CapShader, BlockName::Rigs,
            BlockName::Effects, BlockName::Layout, BlockName::Type,
        ];
        for block in blocks {
            // A block is either keyed (its keys carry the section) or a list block with its own.
            assert_ne!(keys(block).is_empty(), list_block_thm(block).is_none(), "{}", block.canonical());
            assert_eq!(list_block(block).is_some(), list_block_thm(block).is_some(), "{}", block.canonical());
        }
        assert_eq!(lookup(BlockName::Layout, "row").map(|_| keys(BlockName::Layout)[1].thm), Some(Thm::Layo));
        assert_eq!(EFFECTS.iter().find(|k| k.key == "sound").map(|k| k.thm), Some(Thm::Feel));
    }

    #[test]
    fn the_longest_entry_classifies_a_path() {
        assert_eq!(legacy("assets.cats.style"), Some(Legacy::Key(BlockName::Effects, "cats")));
        assert!(matches!(legacy("assets.cats.sprites.sit.image"), Some(Legacy::NotCarried(_))));
        assert_eq!(legacy("palette.dark.deckAngle"), Some(Legacy::Key(BlockName::Palette, "deck")));
        assert!(matches!(legacy("keycap.overrides.return.label"), Some(Legacy::NotCarried(_))));
        assert_eq!(legacy("keycap.overrides.return.fill"), Some(Legacy::Key(BlockName::Keycap, "override")));
        assert_eq!(legacy("surface.unknownKey"), None);
    }

    #[test]
    fn rigs_are_classified_per_kind_and_bind() {
        let binds = ["tapCount", "wpm", "lastKeyXY", "combo", "tapPulse", "time"];
        for kind in ["tapeReel", "turntable", "orbitRing", "pendulum", "searchlight", "piston"] {
            for bind in binds {
                assert_eq!(rig_kdl(kind, bind), Some(Kdl::Draw), "{kind} {bind}");
            }
        }
        for kind in ["eqBars", "gaugeDial"] {
            for bind in binds {
                assert_eq!(rig_kdl(kind, bind), Some(Kdl::Draw), "{kind} {bind}");
            }
        }
        assert_eq!(rig_kdl("unknown", "tapCount"), None);
        assert_eq!(rig_kdl("tapeReel", "unknown"), None);

        let src = "@meow 8.0 for keyboard.theme\nrigs {\n  tapeReel bind tapCount\n  eqBars bind wpm\n  eqBars bind lastKeyXY\n  gaugeDial bind wpm\n}\n";
        let file = crate::parse(src).file.expect("parses");
        let mut sink = Sink::new();
        audit(&file, src, &mut sink);
        let (diags, _) = sink.finish();
        let msgs: Vec<String> = diags.iter().map(|d| d.message.clone()).collect();
        assert!(msgs.is_empty(), "{msgs:?}");
    }

    #[test]
    fn scenes_are_classified_per_kind() {
        for kind in ["none", "clockwork", "snowfall", "waterPond", "inkWash", "typewriterRig"] {
            assert_eq!(scene_kdl(kind), Some(Kdl::Draw), "{kind}");
        }
        assert!(matches!(scene_kdl("constellation"), Some(Kdl::Later(_))));
        assert_eq!(scene_kdl("unknown"), None);

        for (kind, expect_later) in [
            ("clockwork", false),
            ("snowfall", false),
            ("waterPond", false),
            ("inkWash", false),
            ("typewriterRig", false),
            ("constellation", true),
        ] {
            let src = format!("@meow 8.0 for keyboard.theme\neffects {{\n  scene: {kind}\n}}\n");
            let file = crate::parse(&src).file.expect("parses");
            let mut sink = Sink::new();
            audit(&file, &src, &mut sink);
            let (diags, _) = sink.finish();
            assert_eq!(!diags.is_empty(), expect_later, "{kind}: {diags:?}");
        }
    }
}
