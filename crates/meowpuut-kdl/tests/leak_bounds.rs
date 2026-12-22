//! What the builder keeps between builds stays bounded and goes back to nothing: the baked themes (at most four,
//! freed by `release_bakes`) and 字景's worlds (only those a showing drew stay when the keyboard goes away). One test:
//! both stores are one per process.

use meowpuut_kdl::builder::{baked_count, build_keyboard, glyph_hide, glyph_release, glyph_show, glyph_world_count, release_bakes, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, layout_from_capture};

fn phone(dark: bool, width: f32, scene: u8) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), dark);
    l.view_w = width;
    l.glyph_scene = scene;
    l.clock_ms = 500.0;
    l
}

fn build(skin: &str, l: &LayoutState) {
    build_keyboard(ThemeSource::Builtin(skin), l).expect("build");
}

#[test]
fn bakes_and_worlds_stay_bounded_and_go_back_to_nothing() {
    // Bakes: light and dark, upright and turned, over many showings: never more than four, none after a release.
    release_bakes();
    for round in 0..3 {
        for (i, dark) in [false, true].into_iter().enumerate() {
            for width in [440.0, 956.0, 402.0] {
                build("current", &phone(dark, width + round as f32, 0));
                assert!(baked_count() <= 4, "bakes past the cap ({} at round {round}, {i})", baked_count());
            }
        }
        assert_eq!(baked_count(), 4, "the cache fills to its cap");
        release_bakes();
        assert_eq!(baked_count(), 0, "a release lets every bake go");
    }

    // Worlds: one showing walks five legs of the journey: never more than four at once.
    glyph_release();
    glyph_show();
    for scene in 1..=5 {
        build("glyph", &phone(false, 440.0, scene));
        assert!(glyph_world_count() <= 4);
    }
    glyph_hide();
    assert_eq!(glyph_world_count(), 4, "what this showing drew stays");

    // The next showing draws one leg: the rest go when it goes away; a second hide (another way out) keeps it.
    glyph_show();
    build("glyph", &phone(false, 440.0, 5));
    glyph_hide();
    assert_eq!(glyph_world_count(), 1, "only the leg this showing drew stays");
    glyph_hide();
    assert_eq!(glyph_world_count(), 1, "a hide while hidden lets nothing go");

    // A build while hidden counts for the showing to come, as a showing's own does.
    build("glyph", &phone(false, 440.0, 5));
    glyph_show();
    glyph_hide();
    assert_eq!(glyph_world_count(), 1, "a world built before the show is the showing's");

    // A showing that wears another skin lets every world go, with no release from the host.
    for _ in 0..3 {
        glyph_show();
        build("current", &phone(false, 440.0, 0));
        glyph_hide();
        assert_eq!(glyph_world_count(), 0, "no world outlives a showing that drew none");
    }

    // Many showings of 字景: the count holds at one.
    for round in 0..6 {
        glyph_show();
        build("glyph", &phone(round % 2 == 1, 440.0, 2));
        glyph_hide();
        assert_eq!(glyph_world_count(), 1);
    }
    glyph_release();
    assert_eq!(glyph_world_count(), 0);
    release_bakes();
}
