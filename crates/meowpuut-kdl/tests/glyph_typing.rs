//! 字景 typing through `mkd_glyph_event`'s wire: the secret words react only in a readable field, only a chosen word
//! rises, nothing sent while hidden arrives, a key shows in the build it is applied by, a stale clock does not move
//! the world, and each list says what it needs from the host's clock. One test: the event queue and the worlds are
//! one store per process.

use meowpuut_kdl::builder::{
    build_keyboard, built_clock_hz, glyph_event, glyph_event_from_wire, glyph_hide, glyph_release, glyph_show, LayoutState, ThemeSource,
};

fn layout(clock_ms: f32, effects_tier: u8) -> LayoutState {
    LayoutState { clock_ms, effects_tier, ..LayoutState::default() }
}

/// Builds 字景 every tick (12/s) from 0 to `until_ms`, as a host does, and returns the last list.
fn run_to(until_ms: f32, tier: u8) -> Vec<u8> {
    let mut last = Vec::new();
    let mut tick = 0u32;
    loop {
        let clock = (f64::from(tick) * 1000.0 / 12.0) as f32;
        if clock > until_ms {
            return last;
        }
        last = build_keyboard(ThemeSource::Builtin("glyph"), &layout(clock, tier)).expect("glyph build");
        tick += 1;
    }
}

fn send(kind: u8, flags: u8, text: &str) {
    glyph_event(glyph_event_from_wire(kind, 200.0, 200.0, flags, text, text.chars().count() as u32).expect("wire event"));
}

fn build(clock_ms: f32, tier: u8) -> Vec<u8> {
    build_keyboard(ThemeSource::Builtin("glyph"), &layout(clock_ms, tier)).expect("glyph build")
}

/// In a new world, commits `text` at 1 s and returns the list built with it at the same clock.
fn committed_at_1s(text: &str, flags: u8, tier: u8) -> Vec<u8> {
    glyph_release();
    run_to(1000.0, tier);
    send(5, flags, text);
    build(1000.0, tier)
}

#[test]
fn glyph_typing_reacts_in_readable_fields_shows_at_once_and_declares_its_clock() {
    // 喵 is a secret word: in a readable field the cats answer it, unlike any other word (not chosen: nothing rises;
    // level 1, since at level 0 the picture is still and the cats keep still with it).
    let meow = committed_at_1s("喵", 0, 1);
    let other = committed_at_1s("你", 0, 1);
    assert!(meow != other, "喵 committed in a readable field must fire the meow reaction");
    // In a secret field the text never arrives: 喵 and any other word give the same picture.
    let meow_secret = committed_at_1s("喵", 0b100, 1);
    let other_secret = committed_at_1s("你", 0b100, 1);
    assert!(meow_secret == other_secret, "a secret field's text must neither react nor be kept");
    // Only a chosen word rises off the bar, and never from a secret field.
    assert!(committed_at_1s("你", 0b1000, 2) != committed_at_1s("你", 0, 2), "a chosen word rises");
    // (Both chosen, so both make the cats hop: only a word that rose could tell them apart.)
    assert!(committed_at_1s("你", 0b1100, 2) == committed_at_1s("好", 0b1100, 2), "a secret field's word never rises");
    // A space committed on its own is a step, not a reason to hop: unchosen, it draws what nothing committed draws.
    let space = committed_at_1s(" ", 0, 2);
    glyph_release();
    run_to(1000.0, 2);
    assert!(space == build(1000.0, 2), "an unchosen space makes no cat hop");

    // What is sent while the keyboard is hidden never reaches the world.
    let hidden_send = |text: &str| {
        glyph_release();
        run_to(1000.0, 2);
        glyph_hide();
        send(5, 0b1000, text);
        glyph_show();
        build(0.0, 2)
    };
    assert!(hidden_send("喵") == hidden_send("你"), "events between hide and show are dropped");

    // A clock behind the newest one seen (a second host thread) draws the world as it is.
    glyph_release();
    let newest = run_to(2000.0, 2);
    assert!(build(1900.0, 2) == newest, "a stale clock does not move or reset the world");

    // A key's ring shows in the build that applies it, at the same clock (level 2: the depth ring runs).
    let before = build(2000.0, 2);
    assert_eq!(built_clock_hz(), 12, "字景 ticks at 12/s");
    let again = build(2000.0, 2);
    assert!(before == again, "a build at the same clock with nothing new is the same list");
    send(2, 0, "");
    let pressed = build(2000.0, 2);
    assert!(before != pressed, "the key shows in the same build, without the clock moving");
    assert_eq!(built_clock_hz(), 20, "while the ring runs its 50 ms frames need 20 builds a second");
    build_keyboard(ThemeSource::Builtin("glyph"), &layout(2250.0, 2)).expect("glyph build");
    assert_eq!(built_clock_hz(), 12, "the ring is over after 200 ms");

    // A built-in with nothing that moves with the clock asks for no ticking.
    build_keyboard(ThemeSource::Builtin("classic"), &layout(2250.0, 2)).expect("classic build");
    assert_eq!(built_clock_hz(), 0);
}
