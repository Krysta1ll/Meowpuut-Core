//! The same number of characters has to bring the cats to the same place on every device, and the picture has to
//! walk the road the browser prototype walks (Kotlin `JourneyParityTest`). The reference
//! (`tests/data/glyph-journey-parity.json`) is written by `scripts/gen_glyph_journey_parity.js`, which runs the
//! prototype's own `placeAt`.

mod support;

use std::collections::HashMap;

use meowpuut_glyph::journey::{self, places, Journey, MIN_LEN, SPAN};
use meowpuut_glyph::noise::h2;
use meowpuut_glyph::scenes::{self, ALL};
use serde_json::Value;
use support::{arr, i, reference};

fn names() -> Vec<&'static str> {
    ALL.iter().map(|s| s.name).collect()
}

struct Tally {
    characters: i64,
    units: i64,
    stop: usize,
    visits: HashMap<String, u32>,
}

fn tally(r: &Value) -> Tally {
    let t = &r["tally"];
    let visits = t["visits"].as_object().expect("visits").iter().map(|(k, v)| (k.clone(), v.as_u64().expect("a count") as u32)).collect();
    Tally { characters: i(t, "characters"), units: i(t, "units"), stop: i(t, "stop") as usize, visits }
}

/// The walk with the prototype's place lengths, on this engine's own choice of places.
fn walk_with_prototype_lengths(distance: i64) -> (usize, HashMap<&'static str, u32>) {
    let mut journey = Journey::new();
    let names = names();
    let mut seen = HashMap::new();
    let mut sum = 0i64;
    let mut n = 0usize;
    loop {
        *seen.entry(names[journey.place_at(n).scene]).or_insert(0) += 1;
        sum += i64::from(MIN_LEN + (h2(n as i32, 777) * f64::from(SPAN)) as i32);
        if sum > distance {
            return (n + 1, seen);
        }
        n += 1;
    }
}

#[test]
fn the_scenes_are_the_same_and_in_the_same_order_as_the_prototypes() {
    let r = reference("glyph-journey-parity.json");
    let scenes: Vec<&str> = arr(&r, "scenes").iter().map(|v| v.as_str().expect("a name")).collect();
    assert_eq!(scenes, names());
}

#[test]
fn every_place_of_the_road_is_the_scene_the_prototype_walks_to() {
    let r = reference("glyph-journey-parity.json");
    let names = names();
    let mut journey = Journey::new();
    let places = arr(&r, "places");
    assert_eq!(places.len(), 600);
    for (k, p) in places.iter().enumerate() {
        assert_eq!(p["scene"].as_str(), Some(names[journey.place_at(k).scene]), "place {k}");
    }
}

#[test]
fn the_first_place_is_the_sea_and_the_second_is_not_and_a_fresh_journey_is_at_the_sea() {
    let sea = scenes::index_of("海").expect("the sea");
    let mut journey = Journey::new();
    assert_eq!(journey.place_at(0).scene, sea);
    assert_eq!(journey::start(), Some(sea));
    assert_ne!(journey.place_at(1).scene, sea); // no place follows itself
    let fresh = places(journey::distance_of(0), &mut Journey::new());
    assert_eq!(fresh.here, sea);
    assert_eq!(fresh.stop, 1);
    // The first place's own length still comes from its hash.
    assert!((MIN_LEN..MIN_LEN + SPAN).contains(&journey.place_at(0).len));
}

#[test]
fn the_choice_of_places_with_the_prototypes_lengths_is_the_prototypes_walk() {
    let r = reference("glyph-journey-parity.json");
    let t = tally(&r);
    let (n, seen) = walk_with_prototype_lengths(journey::distance_of(t.characters));
    assert_eq!(t.units, journey::distance_of(t.characters));
    assert_eq!(t.stop, n);
    for (name, count) in &t.visits {
        assert_eq!(*count, seen.get(name.as_str()).copied().unwrap_or(0), "{name}");
    }
    assert_eq!(n, 621);
    assert_eq!(seen["海"], 60);
    // The first five places and how long each lasts, as the prototype has them.
    let first: Vec<(String, i64)> = arr(&r, "places")[..5].iter().map(|p| (p["scene"].as_str().unwrap_or("").to_owned(), i(p, "len"))).collect();
    let want: Vec<(String, i64)> = [("海", 3370), ("沙漠", 3408), ("紅葉", 3732), ("火山", 3439), ("月", 2670)].iter().map(|&(s, l)| (s.to_owned(), l)).collect();
    assert_eq!(first, want);
}

/// The same characters are the same stop, with the same visits to each place, and every place lasts what it lasts in the prototype.
#[test]
fn the_same_characters_are_the_same_place_on_every_device() {
    let r = reference("glyph-journey-parity.json");
    let t = tally(&r);
    let names = names();
    let stats = places(journey::distance_of(t.characters), &mut Journey::new());
    assert_eq!(t.stop, stats.stop);
    for (name, count) in &t.visits {
        let at = names.iter().position(|n| n == name).expect("a place of that name");
        assert_eq!(*count, stats.visits[at], "{name}");
    }
    let mut journey = Journey::new();
    for (k, p) in arr(&r, "places").iter().enumerate() {
        assert_eq!(i(p, "len") as i32, journey.place_at(k).len, "length of place {k}");
    }
}

#[test]
fn the_place_of_a_distance_walks_on_and_back_and_the_fog_thickens_before_a_border() {
    let mut journey = Journey::new();
    let first = journey.place_at(0).len;
    assert_eq!(journey.at(0), (0, 0));
    assert_eq!(journey.at(i64::from(first) - 1), (0, 0));
    assert_eq!(journey.at(i64::from(first)), (1, i64::from(first)));
    assert_eq!(journey.at(5), (0, 0), "asked for less, it walks back from the start");
    assert_eq!(journey.fog_at(0), 1.0);
    assert_eq!(journey.fog_at(i64::from(first) - 3), 0.5);
    // a distance no one could type is the furthest the road is walked, not a road worked out for ever
    let (n, from) = journey.at(i64::MAX);
    assert!(n > 0 && from <= journey::MAX_DISTANCE);
    assert_eq!(journey::distance_of(i64::MAX), i64::MAX);
    assert_eq!(journey::distance_of(-5), 0);
}
