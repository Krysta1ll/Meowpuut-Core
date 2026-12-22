//! STUDIO_V2 §4: the component contract (card example ⇒ `verify_component`
//! accepts it), `E-STU-001` ownership, spans mapped back from the neutral
//! merge, and the deterministic combine (renaming, bytes, blame).

use meowpuut_script::site::{verify_component, Policies};
use meowpuut_script::studio::{combine, unchanged, Component, Head};
use meowpuut_script::{mpl_prompt, Code};

fn policies<'a>(contrast: &'a mut dyn FnMut(&meowpuut_script::expand::sample::Sample, &meowpuut_script::Expanded) -> Result<(), String>) -> Policies<'a> {
    Policies { literal: &|_| None, contrast, bodies: &[] }
}

fn verify(src: &str, c: Component) -> meowpuut_script::site::ComponentVerdict {
    let mut ok = |_: &_, _: &_| Ok(());
    verify_component(src, c, policies(&mut ok))
}

#[test]
fn every_component_card_example_passes_its_component_check() {
    for c in Component::ALL {
        let v = verify(mpl_prompt::component_example(c), c);
        if let Err(r) = &v.result {
            panic!("{}: {:?}\nmerged:\n{}", c.id(), r.diagnostics, v.merged.unwrap_or_default());
        }
        let card = mpl_prompt::render_component(c);
        assert!(card.contains(&format!("`@meow 8.0 for {}`", c.host().id())), "{}", c.id());
        assert!(!card.contains("{{"), "{}: an unfilled slot", c.id());
        assert_eq!(Component::from_id(c.id()), Some(c));
    }
}

#[test]
fn foreign_sections_and_headers_are_e_stu_001_on_their_own_lines() {
    let src = "@meow 8.0 for keyboard.theme\n\nkit {\n  accent: #D98E5F\n}\n\nsurface {\n  material: glass 50%\n}\n\npalette light {\n  keys: #FFFFFF text #000000\n  bar: #EEEEEE ink #111111 / #444444\n}\n";
    let v = verify(src, Component::ThemeKeys);
    let r = v.result.expect_err("foreign sections");
    let foreign: Vec<&str> = r.diagnostics.iter().filter(|d| d.code == Code::EStu001).map(|d| &src[d.span.start as usize..d.span.end as usize]).collect();
    assert_eq!(foreign.len(), 3, "{:?}", r.diagnostics);
    assert!(foreign[0].starts_with("kit {"));
    assert_eq!(foreign[1], "material: glass 50%");
    assert_eq!(foreign[2], "bar: #EEEEEE ink #111111 / #444444");
    assert!(v.merged.is_none());
    let canvas = mpl_prompt::example(meowpuut_script::host::HostId::KeyboardCanvas);
    let r = verify(canvas, Component::ThemeDeck).result.expect_err("wrong host");
    assert_eq!(r.diagnostics[0].code, Code::EStu001);
}

#[test]
fn a_piece_is_checked_on_the_neutral_base_with_spans_on_its_own_text() {
    // `paperL` belongs to another component: unknown here, reported on this text.
    let src = "@meow 8.0 for keyboard.theme\n\npalette light {\n  keys: ${paperL} text #000000\n}\n";
    let v = verify(src, Component::ThemeKeys);
    let merged = v.merged.clone().expect("merged");
    assert!(merged.contains("material: glass 53%"), "the base's deck stays:\n{merged}");
    assert_eq!(merged.matches("palette light {").count(), 1, "one block per name:\n{merged}");
    assert!(!merged.contains("keys: #D6D0D0"), "the piece replaces the base's keys line:\n{merged}");
    let r = v.result.expect_err("unknown name");
    let d = r.diagnostics.iter().find(|d| d.code == Code::ENam001).expect("E-NAM-001");
    assert_eq!(&src[d.span.start as usize..d.span.end as usize], "paperL");
}

#[test]
fn combine_renames_collisions_in_table_order_and_is_byte_stable() {
    let deck = "@meow 8.0 for keyboard.theme\n\nlet tone = #D9C9A8\n\npalette light {\n  deck: ${tone}\n}\n";
    let keys = "@meow 8.0 for keyboard.theme\n\nlet tone = #FFFFFF\n\npalette light {\n  keys: ${tone} text #222222\n}\n";
    let kit = mpl_prompt::example(meowpuut_script::host::HostId::Kit);
    let heads = [Head { component: Component::ThemeKeys, source: keys }, Head { component: Component::ThemeDeck, source: deck }];
    let run = || {
        let mut ok = |_: &_, _: &_| Ok(());
        combine(Some(kit), &heads, policies(&mut ok)).expect("combine")
    };
    let (a, b) = (run(), run());
    assert_eq!(a.source, b.source);
    assert_eq!(a.sha256, b.sha256);
    assert!(a.verdict.is_ok(), "{:?}\n{}", a.verdict.as_ref().err().map(|r| &r.diagnostics), a.source);
    assert!(a.source.contains("let tone = #D9C9A8") && a.source.contains("let keys_tone = #FFFFFF"), "{}", a.source);
    assert!(a.source.contains("keys: ${keys_tone} text #222222"), "{}", a.source);
    assert!(a.source.contains("bar: #F2EAEB"), "base lines no piece owns stay:\n{}", a.source);
    assert_eq!(meowpuut_script::format(&a.source).expect("parses").value, a.source, "canonical");

    let broken = "@meow 8.0 for keyboard.theme\n\npalette light {\n  bar: ${nope} ink #111111 / #444444\n}\n";
    let mut ok = |_: &_, _: &_| Ok(());
    let c = combine(None, &[heads[0], Head { component: Component::ThemeBar, source: broken }], policies(&mut ok)).expect("combine");
    let r = c.verdict.expect_err("unknown name");
    let i = r.diagnostics.iter().position(|d| d.code == Code::ENam001).expect("E-NAM-001");
    assert_eq!(c.blame[i], Some(Component::ThemeBar));
}

#[test]
fn an_identical_revision_is_e_stu_002() {
    let head = mpl_prompt::component_example(Component::ThemeBar);
    let spaced = head.replace("\n\n", "\n\n\n");
    assert_eq!(unchanged(&spaced, head).map(|d| d.code), Some(Code::EStu002));
    assert!(unchanged(&head.replace("capsule", "scroll"), head).is_none());
}
