//! The journey's place for the ledger (`mp_glyph_place_of_characters`, cargo feature `glyph`).
//! Run: cargo test -p meowpuut-ffi --features glyph --test glyph_place_abi
#![cfg(feature = "glyph")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use meowpuut_ffi::*;
use meowpuut_glyph::journey::{self, Journey};
use meowpuut_glyph::scenes::{self, ALL};

const HEADER: &str = include_str!("../include/meowpuut.h");

/// The fewest characters that reach `units` (non-negative) of the journey.
fn ceil_characters(units: i64) -> i64 {
    (units + journey::UNITS_PER_CHARACTER - 1) / journey::UNITS_PER_CHARACTER
}

#[test]
fn the_place_is_where_the_journey_has_got_to() {
    let sea = scenes::index_of("海").unwrap();
    assert_eq!(mp_glyph_place_of_characters(0) as usize, sea);
    assert_eq!(mp_glyph_place_of_characters(-1) as usize, sea);
    assert_eq!(mp_glyph_place_of_characters(i64::MIN) as usize, sea);
    // The same answer as the journey page's own walk (Kotlin `JourneyStats.places`), at and around every border
    // of the first places and at counts far along.
    let mut road = Journey::new();
    let mut from = 0i64;
    for n in 0..60 {
        let len = i64::from(road.place_at(n).len);
        let scene = road.place_at(n).scene as u32;
        for units in [from, from + 1, from + len - 1] {
            let characters = ceil_characters(units);
            let expected = journey::places(journey::distance_of(characters), &mut Journey::new()).here as u32;
            assert_eq!(mp_glyph_place_of_characters(characters), expected, "{characters} characters");
        }
        // The first and the last whole character inside place n.
        assert_eq!(mp_glyph_place_of_characters(ceil_characters(from)), scene, "place {n}");
        assert_eq!(mp_glyph_place_of_characters((from + len - 1) / journey::UNITS_PER_CHARACTER), scene, "place {n}");
        from += len;
    }
    for characters in [1_000_i64, 123_456, 2_000_000, 9_999_999] {
        let expected = journey::places(journey::distance_of(characters), &mut Journey::new()).here as u32;
        assert_eq!(mp_glyph_place_of_characters(characters), expected);
    }
    // (A count past journey::MAX_DISTANCE is capped by the journey itself: meowpuut-glyph tests/journey_parity.rs.)
}

#[test]
fn header_declares_it_inside_the_glyph_section() {
    let open = HEADER.find("#ifdef MEOWPUUT_GLYPH\n").unwrap();
    let close = HEADER.find("#endif // MEOWPUUT_GLYPH\n").unwrap();
    let decl = "uint32_t mp_glyph_place_of_characters(int64_t characters);";
    let at = HEADER.find(decl).expect(decl);
    assert!(open < at && at < close);
    assert_eq!(HEADER.matches("mp_glyph_place_of_characters(int64_t").count(), 1);
}

/// It is called on the ledger's flush, about once a minute: a long journey stays well inside a frame.
#[test]
fn a_long_journey_is_quick() {
    let start = std::time::Instant::now();
    let place = mp_glyph_place_of_characters(5_000_000);
    let took = start.elapsed();
    assert!(place < ALL.len() as u32);
    eprintln!("place of 5,000,000 characters: {took:?}");
    assert!(took.as_millis() < 500, "{took:?}");
}
