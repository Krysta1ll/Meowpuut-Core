//! 字景 never shows where a key was pressed in a sensitive field (`LayoutState.sensitive`) or for a secret field's
//! event (`mkd_glyph_event` flags bit 2): no depth ring in the land and no place in the world, so a list built after
//! the press is the same whichever key it was. Dev diary `2026-12-06-core-glyph-ring-sensitive`. One test: the
//! worlds and the event queue are one store per process.

use meowpuut_kdl::builder::{build_keyboard, built_clock_hz, glyph_event, glyph_event_from_wire, glyph_release, LayoutState, ThemeSource};

fn layout(clock_ms: f32, sensitive: bool) -> LayoutState {
    // Effects tier 2: the depth ring runs (level 2).
    LayoutState { clock_ms, effects_tier: 2, sensitive, ..LayoutState::default() }
}

fn build(clock_ms: f32, sensitive: bool) -> Vec<u8> {
    build_keyboard(ThemeSource::Builtin("glyph"), &layout(clock_ms, sensitive)).expect("glyph build")
}

/// In a new world built every tick to 2 s, presses Space at (`x`, `y`) with `flags` and returns the list built with
/// it, and the clock rate that list asks for.
fn space_at(x: f32, y: f32, flags: u8, sensitive: bool) -> (Vec<u8>, u16) {
    glyph_release();
    for tick in 0..=24u32 {
        build((f64::from(tick) * 1000.0 / 12.0) as f32, sensitive);
    }
    glyph_event(glyph_event_from_wire(2, x, y, flags, "", 0).expect("wire event"));
    let list = build(2000.0, sensitive);
    (list, built_clock_hz())
}

#[test]
fn glyph_keeps_no_key_place_in_sensitive_or_secret_fields() {
    // Control: in a plain field the ring runs (20 builds a second) and where the key was shows in the list.
    let (plain_a, hz) = space_at(200.0, 200.0, 0, false);
    assert_eq!(hz, 20, "a plain field's key sends out the depth ring");
    let (plain_b, _) = space_at(60.0, 120.0, 0, false);
    assert!(plain_a != plain_b, "in a plain field the place of the key shows (else this test could not see a leak)");

    // A sensitive layout: no ring, and the same picture whichever key was pressed.
    let (sens_a, hz) = space_at(200.0, 200.0, 0, true);
    assert_eq!(hz, 12, "no depth ring in a sensitive field");
    let (sens_b, _) = space_at(60.0, 120.0, 0, true);
    assert!(sens_a == sens_b, "a sensitive field's key leaves its place nowhere in the list");

    // A secret field's event (bit 2) keeps no place either, even when the layout is not marked sensitive.
    let (secret_a, hz) = space_at(200.0, 200.0, 0b100, false);
    assert_eq!(hz, 12, "no depth ring for a secret field's key");
    let (secret_b, _) = space_at(60.0, 120.0, 0b100, false);
    assert!(secret_a == secret_b, "a secret field's key leaves its place nowhere in the list");
}
