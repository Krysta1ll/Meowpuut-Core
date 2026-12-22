use super::share_forms;

const GAME: &str = include_str!("../../tests/corpus/docs/CANVAS-03.meow");
const PALETTE: &str = include_str!("../../tests/corpus/docs/LANGUAGE-01.meow");

/// Renames, new constants, a recoloured sprite and edited comments keep the
/// structure stream; one more statement changes it.
#[test]
fn structure_survives_surface_edits_only() {
    let base = share_forms(GAME).expect("corpus game parses");
    let variant = GAME
        .replace("fish", "snack")
        .replace("crash", "boom")
        .replace("GRAVITY", "PULL")
        .replace("= 420", "= 777")
        .replace("\"thud\"", "\"bonk\"")
        .replace("1211111", "1311111")
        .replace("// 魚乾", "// 小魚");
    let variant = share_forms(&variant).expect("variant parses");
    assert_ne!(base.canonical, variant.canonical);
    assert!(base.structure.is_some());
    assert_eq!(base.structure, variant.structure);

    let changed = GAME.replace("on start { reset() }", "on start {\n  reset()\n  reset()\n}");
    let changed = share_forms(&changed).expect("changed parses");
    assert_ne!(base.structure, changed.structure);
}

#[test]
fn palette_only_and_legacy_scripts_have_no_structure() {
    let t0 = share_forms(PALETTE).expect("palette theme parses");
    assert_eq!(t0.structure, None);

    let legacy = share_forms("@meow 6.0\n# a note\npalette {   # trailing\n  bg:   #FFFFFF\n\n}\n").expect("legacy");
    assert_eq!(legacy.canonical, "@meow 6.0\npalette {\nbg: #FFFFFF\n}\n");
    assert_eq!(legacy.structure, None);
}
