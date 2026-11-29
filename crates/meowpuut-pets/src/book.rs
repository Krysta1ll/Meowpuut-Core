//! The paw book: at most one mark per local day, for the last [`BOOK_DAYS`] days.
//!
//! A mark holds only the local day index, a size band (0–4) of the words
//! committed that day, which cats were there, which parts of the day had
//! activity and (format version 2) where the journey had got to that day, as a
//! 4-bit place code. No text, no times of day beyond the five day parts, no
//! distance.
//!
//! The book is a ring indexed by `day % BOOK_DAYS`. Joining two books slot by
//! slot (the later day wins, the same day combines field by field with max/OR,
//! and the place with [`further`]) is commutative, associative and idempotent,
//! so copies kept by several processes can be merged in any order.
//!
//! # The day's place, and which of two is further
//!
//! The journey (`meowpuut-glyph`, `journey.rs`) is not a loop in a fixed
//! order. It is an endless road of places, each 2,400–3,999 units long (300 to
//! 500 committed characters), whose scene is picked by a hash of its number:
//! the first is always the sea, a common place never follows itself, and the
//! rare places (月, a share of 0.1; 月球, 0.04) come only from the third place
//! on and never twice running. Scenes recur, so a scene says nothing about how
//! far along the road it lies; the place's number would, but it does not fit
//! in the four bits a day was given (FINAL.md §10, question 7 (b)). The writer
//! passes the place in (`mp_glyph_place_of_characters`), so this crate needs
//! no journey.
//!
//! Copies of one day can disagree: two computers merged through Steam Cloud,
//! two processes flushing one file. The day keeps the place furthest along the
//! road in the one sense the scene itself carries, how far the cats must have
//! walked before they can be there at all:
//!
//! 1. unknown ([`PLACE_UNKNOWN`]) is below every place, so a copy from before
//!    version 2 never hides a place another copy knows;
//! 2. the sea is where every road begins (distance 0): the nearest place;
//! 3. the common places can come from the second place on, each as early as
//!    any other, so they tie; the tie is broken by place index, fixed by the
//!    format (codes 13–15, places not drawn yet, count as common, by code);
//! 4. the rare places come only from the third place on and, on average, after
//!    1 / share places: further than every common one, and the rarer the
//!    further (月, then 月球).
//!
//! That is a total order ([`ROAD_ORDER`]), so the join, the higher of the two,
//! is commutative, associative and idempotent, and it is always one of the
//! two: a place the cats really were in that day on some copy. On the first
//! days of a journey it is exactly "further": a copy that has left the sea is
//! ahead of one still in it. Within one copy, a day that walked through several
//! places keeps the highest of those it was in when it was flushed. The order
//! is part of the format: changing it changes where copies converge.

/// Days kept in the ring.
pub const BOOK_DAYS: usize = 400;

use crate::achievements::place;

/// Who bits: Mimimo.
pub const WHO_MIMIMO: u8 = 1;
/// Who bits: Momo.
pub const WHO_MOMO: u8 = 2;
/// Largest size band.
pub const MAX_SIZE: u8 = 4;
/// All day-part bits (`1 << DayPart as u8`, five parts).
pub const PART_BITS: u8 = 0b1_1111;
/// Place code of a day recorded before version 2, or with no place.
pub const PLACE_UNKNOWN: u8 = 0;
/// The largest place code: four bits. A place index `i` (0–14) is stored as `i + 1`.
pub const PLACE_CODE_MAX: u8 = 15;

/// Place codes from the nearest to the furthest along the road (see the module
/// documentation). Codes are place index + 1, the index being the place's
/// position in `meowpuut_glyph::scenes::ALL`, as in [`crate::achievements::place`]
/// (checked against the journey by `meowpuut-ffi/tests/glyph_place_abi.rs`).
pub const ROAD_ORDER: [u8; 16] = [
    PLACE_UNKNOWN,
    place::SEA + 1, // where every road begins
    place::FIELD + 1,
    place::STREET + 1,
    place::BAMBOO + 1,
    place::SNOW + 1,
    place::FUJI + 1,
    place::HONG_KONG + 1,
    place::VOLCANO + 1,
    place::DESERT + 1,
    place::MAPLE + 1,
    place::COUNT + 1, // codes 13–15: places not drawn yet, counted as common
    place::COUNT + 2,
    place::COUNT + 3,
    place::MOON + 1,  // 月, rare (a share of 0.1)
    place::LUNAR + 1, // 月球, rarer (0.04)
];

/// Each code's position in [`ROAD_ORDER`].
const RANK: [u8; 16] = {
    let mut rank = [0u8; 16];
    let mut i = 0;
    while i < ROAD_ORDER.len() {
        rank[ROAD_ORDER[i] as usize] = i as u8;
        i += 1;
    }
    rank
};

/// The place code that is further along the road (see the module
/// documentation); either argument when they are equal. Codes above
/// [`PLACE_CODE_MAX`] are never stored and count as unknown.
pub const fn further(a: u8, b: u8) -> u8 {
    if rank(b) > rank(a) {
        b
    } else {
        a
    }
}

const fn rank(code: u8) -> u8 {
    if code <= PLACE_CODE_MAX {
        RANK[code as usize]
    } else {
        0
    }
}

/// One local day. `day == 0` marks an empty slot (1970-01-01 is never recorded).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Mark {
    /// Local day index (days since 1970-01-01 in the device's time zone).
    pub day: u32,
    /// Committed-words band 0–4 (see [`size_band`]).
    pub size: u8,
    /// [`WHO_MIMIMO`] | [`WHO_MOMO`].
    pub who: u8,
    /// Day parts with activity, `1 << DayPart`.
    pub part: u8,
    /// Where the journey had got to that day: [`PLACE_UNKNOWN`] for a day
    /// recorded before version 2 (the journey page draws it as "the earlier
    /// road is rolled up"), otherwise the place index + 1 ([`Self::place_index`]).
    pub place: u8,
}

impl Mark {
    pub const fn is_empty(&self) -> bool {
        self.day == 0
    }

    /// The place index the cats had walked to that day, or `None` when unknown.
    pub const fn place_index(&self) -> Option<u8> {
        match self.place {
            PLACE_UNKNOWN => None,
            code => Some(code - 1),
        }
    }

    /// Lattice join: the later day wins; the same day combines.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        match self.day.cmp(&other.day) {
            core::cmp::Ordering::Greater => self,
            core::cmp::Ordering::Less => other,
            core::cmp::Ordering::Equal => Self {
                day: self.day,
                size: self.size.max(other.size),
                who: self.who | other.who,
                part: self.part | other.part,
                place: further(self.place, other.place),
            },
        }
    }

    /// A mark as stored: fields clamped to their ranges.
    pub(crate) fn valid(&self) -> bool {
        if self.day == 0 {
            return self.size == 0 && self.who == 0 && self.part == 0 && self.place == PLACE_UNKNOWN;
        }
        self.size <= MAX_SIZE && self.who <= (WHO_MIMIMO | WHO_MOMO) && self.part <= PART_BITS && self.place <= PLACE_CODE_MAX
    }
}

/// Size band of the graphemes committed on one day. Bands, not counts, are
/// what the book shows ("a few words", "quite a lot").
pub const fn size_band(graphemes: u32) -> u8 {
    match graphemes {
        0..=99 => 0,
        100..=499 => 1,
        500..=1499 => 2,
        1500..=3999 => 3,
        _ => 4,
    }
}

/// Ring of marks; see the module documentation.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct PawBook {
    slots: [Mark; BOOK_DAYS],
}

impl Default for PawBook {
    fn default() -> Self {
        Self { slots: [Mark::default(); BOOK_DAYS] }
    }
}

impl PawBook {
    /// Adds activity to `day` (joined into its slot). Day 0 is ignored, and a
    /// slot already holding a later day keeps it.
    pub fn record(&mut self, day: u32, size: u8, who: u8, part: u8) {
        if day == 0 {
            return;
        }
        let mark = Mark {
            day,
            size: size.min(MAX_SIZE),
            who: who & (WHO_MIMIMO | WHO_MOMO),
            part: part & PART_BITS,
            place: PLACE_UNKNOWN,
        };
        self.join_slot(mark);
    }

    /// Records that on `day` the journey had got to the place with this code
    /// (joined into its slot with [`further`]). Day 0, [`PLACE_UNKNOWN`] and a
    /// code above [`PLACE_CODE_MAX`] are ignored; a slot already holding a
    /// later day keeps it.
    pub fn reach(&mut self, day: u32, code: u8) {
        if day == 0 || code == PLACE_UNKNOWN || code > PLACE_CODE_MAX {
            return;
        }
        self.join_slot(Mark { day, place: code, ..Mark::default() });
    }

    fn join_slot(&mut self, mark: Mark) {
        let slot = &mut self.slots[mark.day as usize % BOOK_DAYS];
        *slot = slot.join(mark);
    }

    /// True when some day has a known place (the state then needs version 2).
    pub fn has_places(&self) -> bool {
        self.slots.iter().any(|m| m.place != PLACE_UNKNOWN)
    }

    /// The mark for `day`, if the ring still holds it.
    pub fn get(&self, day: u32) -> Option<Mark> {
        let mark = self.slots[day as usize % BOOK_DAYS];
        (day != 0 && mark.day == day).then_some(mark)
    }

    /// Joins another book into this one, slot by slot.
    pub fn merge(&mut self, other: &Self) {
        for (mine, theirs) in self.slots.iter_mut().zip(other.slots.iter()) {
            *mine = mine.join(*theirs);
        }
    }

    /// Non-empty marks, oldest day first.
    pub fn marks(&self) -> impl Iterator<Item = Mark> + '_ {
        let mut start = 0;
        let mut latest = 0;
        for (i, mark) in self.slots.iter().enumerate() {
            if mark.day > latest {
                latest = mark.day;
                start = i;
            }
        }
        // The slot after the latest day holds the oldest kept day.
        (1..=BOOK_DAYS).map(move |k| self.slots[(start + k) % BOOK_DAYS]).filter(|m| !m.is_empty())
    }

    pub fn len(&self) -> usize {
        self.slots.iter().filter(|m| !m.is_empty()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn slots(&self) -> &[Mark; BOOK_DAYS] {
        &self.slots
    }

    /// Builds a book from stored slots; `None` unless every slot is valid and
    /// sits at `day % BOOK_DAYS`.
    pub(crate) fn from_slots(slots: [Mark; BOOK_DAYS]) -> Option<Self> {
        let ok = slots
            .iter()
            .enumerate()
            .all(|(i, m)| m.valid() && (m.day == 0 || m.day as usize % BOOK_DAYS == i));
        ok.then_some(Self { slots })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_cover_every_count() {
        assert_eq!([0, 99, 100, 499, 500, 1499, 1500, 3999, 4000, u32::MAX].map(size_band), [0, 0, 1, 1, 2, 2, 3, 3, 4, 4]);
    }

    #[test]
    fn ring_keeps_the_last_400_days_in_order() {
        let mut book = PawBook::default();
        assert!(book.is_empty());
        for day in 20_000..20_500 {
            book.record(day, (day % 5) as u8, WHO_MOMO, 1);
        }
        assert_eq!(book.len(), BOOK_DAYS);
        let days: Vec<u32> = book.marks().map(|m| m.day).collect();
        assert_eq!(days, (20_100..20_500).collect::<Vec<_>>());
        assert_eq!(book.get(20_099), None);
        assert_eq!(book.get(20_499).map(|m| m.size), Some(4));
        // An older day never overwrites a newer one in its slot.
        book.record(20_099, 4, WHO_MIMIMO, 2);
        assert_eq!(book.get(20_499).map(|m| m.who), Some(WHO_MOMO));
        assert_eq!(book.get(20_099), None);
        // The same day combines.
        book.record(20_499, 0, WHO_MIMIMO, 4);
        assert_eq!(book.get(20_499), Some(Mark { day: 20_499, size: 4, who: 3, part: 5, place: PLACE_UNKNOWN }));
        book.record(0, 4, 3, 3);
        assert_eq!(book.len(), BOOK_DAYS);
    }

    #[test]
    fn record_clamps_fields() {
        let mut book = PawBook::default();
        book.record(7, 200, 0xff, 0xff);
        assert_eq!(book.get(7), Some(Mark { day: 7, size: 4, who: 3, part: PART_BITS, place: PLACE_UNKNOWN }));
        assert!(PawBook::from_slots(*book.slots()).is_some());
        let mut slots = *book.slots();
        slots[8] = Mark { day: 7, ..Mark::default() };
        assert!(PawBook::from_slots(slots).is_none());
        // An empty slot with a place, or a code past four bits, is not a stored mark.
        let mut slots = *book.slots();
        slots[9] = Mark { place: 1, ..Mark::default() };
        assert!(PawBook::from_slots(slots).is_none());
        let mut slots = *book.slots();
        slots[7].place = PLACE_CODE_MAX + 1;
        assert!(PawBook::from_slots(slots).is_none());
        slots[7].place = PLACE_CODE_MAX;
        assert!(PawBook::from_slots(slots).is_some());
        // Every field is bounded, on a kept day and (all zero) on an empty slot.
        for bad in [Mark { size: MAX_SIZE + 1, ..slots[7] }, Mark { part: PART_BITS + 1, ..slots[7] }] {
            let mut s = slots;
            s[7] = bad;
            assert!(PawBook::from_slots(s).is_none(), "{bad:?}");
        }
        for bad in [Mark { size: 1, ..Mark::default() }, Mark { who: 1, ..Mark::default() }, Mark { part: 1, ..Mark::default() }] {
            let mut s = slots;
            s[9] = bad;
            assert!(PawBook::from_slots(s).is_none(), "{bad:?}");
        }
        assert_eq!(book.get(0), None);
    }

    #[test]
    fn road_order_ranks_every_code_once_with_unknown_lowest() {
        let mut seen = [false; 16];
        for code in ROAD_ORDER {
            assert!(!seen[usize::from(code)], "code {code} twice");
            seen[usize::from(code)] = true;
        }
        assert_eq!(ROAD_ORDER[0], PLACE_UNKNOWN);
        for (i, code) in ROAD_ORDER.iter().enumerate() {
            assert_eq!(usize::from(RANK[usize::from(*code)]), i);
        }
        // The sea first, the rare ones last, 月球 (rarer) after 月.
        assert_eq!((ROAD_ORDER[1], ROAD_ORDER[14], ROAD_ORDER[15]), (2, 6, 12));
    }

    #[test]
    fn further_is_a_total_order_on_codes() {
        for a in 0..=PLACE_CODE_MAX {
            assert_eq!(further(a, a), a);
            assert_eq!(further(a, PLACE_UNKNOWN), a, "unknown never wins");
            // Out-of-range codes count as unknown.
            assert_eq!(further(a, PLACE_CODE_MAX + 1), a);
            assert_eq!(further(200, a), if a == PLACE_UNKNOWN { 200 } else { a });
            for b in 0..=PLACE_CODE_MAX {
                let ab = further(a, b);
                assert!(ab == a || ab == b, "one of the two");
                assert_eq!(ab, further(b, a));
                for c in 0..=PLACE_CODE_MAX {
                    assert_eq!(further(ab, c), further(a, further(b, c)));
                }
            }
        }
        // The sea is behind every other place; the rare ones are ahead of every common one.
        assert_eq!(further(2, 1), 1);
        assert_eq!(further(11, 6), 6);
        assert_eq!(further(6, 12), 12);
        assert_eq!(further(15, 6), 6);
        assert_eq!(further(3, 1), 3);
    }

    #[test]
    fn reach_joins_the_place_and_ignores_what_cannot_be_stored() {
        let mut book = PawBook::default();
        assert!(!book.has_places());
        book.record(20_000, 1, WHO_MIMIMO, 2);
        book.reach(20_000, 3);
        assert_eq!(book.get(20_000).map(|m| (m.size, m.who, m.part, m.place)), Some((1, WHO_MIMIMO, 2, 3)));
        assert_eq!(book.get(20_000).and_then(|m| m.place_index()), Some(2));
        assert!(book.has_places());
        // The sea is behind the street; the moon is ahead of both.
        book.reach(20_000, 2);
        assert_eq!(book.get(20_000).map(|m| m.place), Some(3));
        book.reach(20_000, 6);
        assert_eq!(book.get(20_000).map(|m| m.place), Some(6));
        // A place alone makes a mark; nothing else on it.
        book.reach(20_001, 1);
        assert_eq!(book.get(20_001), Some(Mark { day: 20_001, place: 1, ..Mark::default() }));
        // Ignored: day 0, unknown, past four bits, and an older day in a slot that holds a later one.
        let before = book.clone();
        book.reach(0, 4);
        book.reach(20_002, PLACE_UNKNOWN);
        book.reach(20_002, PLACE_CODE_MAX + 1);
        book.reach(20_000 - BOOK_DAYS as u32, 12);
        assert_eq!(book, before);
        // A later day takes the slot over, place and all.
        book.reach(20_000 + BOOK_DAYS as u32, 5);
        assert_eq!(book.get(20_000), None);
        assert_eq!(book.get(20_400).map(|m| (m.size, m.place)), Some((0, 5)));
        assert_eq!(Mark::default().place_index(), None);
    }
}
