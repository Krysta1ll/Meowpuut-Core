//! Version 1 → version 2 of the persisted state, from real version-1 bytes:
//! `tests/ledger-v1.json`, written by the version-1 encoder the phones ship
//! (golden moment cases, two months of a phone keyboard, a wrapped ring with
//! saturated counters, a cleared ledger, and their flushed deltas).
//!
//! What must hold: every version-1 file reads, every day in it has an unknown
//! place, writing it back gives the same bytes, and the first place recorded
//! makes it version 2 without losing or changing anything else.

#[path = "support/golden.rs"]
mod golden;

use golden::Json;
use meowpuut_pets::book::{Mark, BOOK_DAYS, PLACE_UNKNOWN};
use meowpuut_pets::codec::{Delta, PetState, DELTA_BYTES, STATE_BYTES, VERSION, VERSION_1};
use meowpuut_pets::moments::{Ambience, Clock, Director, Trigger};

const FIXTURE: &str = include_str!("ledger-v1.json");

fn unhex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2));
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap()).collect()
}

struct V1State {
    name: String,
    bytes: Vec<u8>,
    graphemes: u64,
    epoch: u32,
    marks: usize,
}

fn states() -> Vec<V1State> {
    let root = golden::parse(FIXTURE);
    assert_eq!(root.get("format").map(Json::str), Some("meowpuut-pets-ledger-v1-1"));
    let out: Vec<V1State> = root
        .get("states")
        .unwrap()
        .arr()
        .iter()
        .map(|s| V1State {
            name: s.get("name").unwrap().str().to_owned(),
            bytes: unhex(s.get("hex").unwrap().str()),
            graphemes: s.get("graphemes").unwrap().str().parse().unwrap(),
            epoch: u32::try_from(s.get("epoch").unwrap().num()).unwrap(),
            marks: usize::try_from(s.get("marks").unwrap().num()).unwrap(),
        })
        .collect();
    assert!(out.len() >= 16, "fixture states");
    out
}

fn deltas() -> Vec<(String, Vec<u8>)> {
    let root = golden::parse(FIXTURE);
    root.get("deltas")
        .unwrap()
        .arr()
        .iter()
        .map(|d| (d.get("name").unwrap().str().to_owned(), unhex(d.get("hex").unwrap().str())))
        .collect()
}

fn marks(s: &PetState) -> Vec<Mark> {
    s.book.marks().collect()
}

#[test]
fn every_v1_state_reads_with_unknown_places_and_writes_back_the_same_bytes() {
    for v1 in states() {
        let name = &v1.name;
        assert_eq!((v1.bytes.len(), v1.bytes[2]), (STATE_BYTES, VERSION_1), "{name}");
        let state = PetState::from_bytes(&v1.bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(PetState::load(&v1.bytes), state, "{name}");
        assert_eq!(state.to_bytes().as_slice(), v1.bytes.as_slice(), "{name}: written back byte for byte");
        assert_eq!(state.version(), VERSION_1, "{name}");
        assert_eq!((state.snapshot.committed_graphemes, state.epoch, state.book.len()), (v1.graphemes, v1.epoch, v1.marks), "{name}");
        assert!(state.book.marks().all(|m| m.place == PLACE_UNKNOWN && m.place_index().is_none()), "{name}: places unknown");
        // A merge with itself, or with a fresh copy, keeps it version 1 and the same.
        let mut again = state.clone();
        again.merge(&PetState::default());
        again.merge(&state);
        assert_eq!(again.to_bytes().as_slice(), v1.bytes.as_slice(), "{name}");
    }
}

#[test]
fn every_v1_delta_reads_without_a_place_and_writes_back_the_same_bytes() {
    let all = deltas();
    assert!(all.len() >= 10);
    for (name, bytes) in all {
        assert_eq!((bytes.len(), bytes[2]), (DELTA_BYTES, VERSION_1), "{name}");
        let delta = Delta::from_bytes(&bytes).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(delta.place, PLACE_UNKNOWN, "{name}");
        assert_eq!(delta.to_bytes().as_slice(), bytes.as_slice(), "{name}");
    }
}

/// The smallest migration: one place on one kept day. Only the version byte, that day's `who` byte (its high
/// four bits) and the checksum change; every other day still has no place.
#[test]
fn one_place_turns_a_v1_file_into_v2_and_changes_nothing_else() {
    for v1 in states() {
        let name = &v1.name;
        let mut state = PetState::from_bytes(&v1.bytes).unwrap();
        let Some(day) = state.book.marks().last().map(|m| m.day) else { continue };
        let before = marks(&state);
        state.book.reach(day, 6);
        let v2 = state.to_bytes();
        assert_eq!(v2[2], VERSION, "{name}");
        let who_at = 80 + (day as usize % BOOK_DAYS) * 7 + 5;
        let changed: Vec<usize> = (0..STATE_BYTES).filter(|&i| v2[i] != v1.bytes[i]).collect();
        let mut expected = vec![2, who_at];
        expected.extend((STATE_BYTES - 4..STATE_BYTES).filter(|&i| v2[i] != v1.bytes[i]));
        assert_eq!(changed, expected, "{name}");
        assert_eq!((v2[who_at] >> 4, v2[who_at] & 0x0F), (6, v1.bytes[who_at]), "{name}");
        let back = PetState::from_bytes(&v2).unwrap();
        assert_eq!(back, state, "{name}");
        for (old, new) in before.iter().zip(back.book.marks()) {
            assert_eq!(new, Mark { place: if old.day == day { 6 } else { PLACE_UNKNOWN }, ..*old }, "{name}");
        }
    }
}

/// A PC input method upgraded onto a phone-made (version-1) file: it types on a new day, records the place on
/// its flush (lock, read, apply its delta, merge its live state, write, merge back) and the file becomes
/// version 2. The old days keep everything and their places stay unknown ("the earlier road is rolled up").
#[test]
fn a_writer_upgraded_onto_a_v1_file_keeps_the_old_days_and_adds_the_place() {
    for v1 in states() {
        let name = &v1.name;
        let disk_v1 = PetState::from_bytes(&v1.bytes).unwrap();
        let mut live = Director::new(disk_v1.clone());
        let today = disk_v1.book.marks().last().map_or(20_700, |m| m.day + 3).max(disk_v1.daily.day + 1);
        let clock = Clock { mono_ms: 1_000, day: today, minute: 600 };
        live.decide(Trigger::Commit(320), &Ambience { cats: 3, ..Ambience::default() }, clock, 0);
        assert!(live.reach(2, clock), "{name}: 街");
        let delta = live.take_delta();
        assert_eq!((delta.place, delta.version()), (3, VERSION), "{name}");

        let mut disk = PetState::from_bytes(&v1.bytes).unwrap();
        disk.apply_delta(&Delta::from_bytes(&delta.to_bytes()).unwrap());
        disk.merge(live.state());
        let written = disk.to_bytes();
        assert_eq!(written[2], VERSION, "{name}");
        let after = PetState::from_bytes(&written).unwrap();
        live.merge(&after);
        assert_eq!(live.state(), &after, "{name}: the writer adopts the file");

        assert_eq!(after.epoch, v1.epoch, "{name}");
        assert_eq!(after.snapshot.committed_graphemes, v1.graphemes.saturating_add(320), "{name}");
        assert_eq!((after.snapshot.mimimo, after.snapshot.momo), (disk_v1.snapshot.mimimo, disk_v1.snapshot.momo), "{name}");
        let new_day = after.book.get(today).unwrap();
        assert_eq!((new_day.size, new_day.place_index()), (1, Some(2)), "{name}");
        // Every day the old file kept is still there, unchanged, with no place; at most one fell off the ring.
        let kept: Vec<Mark> = marks(&after).into_iter().filter(|m| m.day != today).collect();
        let old = marks(&disk_v1);
        assert!(old.len() - kept.len() <= 1, "{name}");
        for m in &kept {
            assert_eq!(Some(*m), disk_v1.book.get(m.day), "{name}: day {}", m.day);
            assert_eq!(m.place_index(), None, "{name}: day {}", m.day);
        }
    }
}

/// A phone's version-1 copy and a PC's version-2 copy of one ledger merge (same epoch) in either order: the
/// places survive, the days only the phone has stay unknown, and merging again changes nothing.
#[test]
fn v1_and_v2_copies_merge_either_way() {
    let all = states();
    let phone = PetState::from_bytes(&all.iter().find(|s| s.name == "phone: two months").unwrap().bytes).unwrap();
    let month = PetState::from_bytes(&all.iter().find(|s| s.name == "phone: one month").unwrap().bytes).unwrap();
    // The PC copy: the first month, with a place on every other day it has.
    let mut pc = month.clone();
    for (i, m) in month.book.marks().enumerate() {
        if i % 2 == 0 {
            pc.book.reach(m.day, 1 + (i % 12) as u8);
        }
    }
    assert_eq!(pc.version(), VERSION);
    let mut ab = phone.clone();
    ab.merge(&pc);
    let mut ba = pc.clone();
    ba.merge(&phone);
    assert_eq!(ab, ba);
    let mut again = ab.clone();
    again.merge(&pc);
    again.merge(&phone);
    assert_eq!(again, ab);
    for m in ab.book.marks() {
        let expected = pc.book.get(m.day).map_or(PLACE_UNKNOWN, |p| p.place);
        assert_eq!(m.place, expected, "day {}", m.day);
        assert_eq!(Mark { place: PLACE_UNKNOWN, ..m }, phone.book.get(m.day).unwrap().join(month.book.get(m.day).unwrap_or_default()));
    }
    assert_eq!(PetState::from_bytes(&ab.to_bytes()), Ok(ab.clone()));
    assert_eq!(ab.to_bytes()[2], VERSION);
}
