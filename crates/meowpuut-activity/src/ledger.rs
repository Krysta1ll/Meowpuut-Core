//! The time ledger: for each of the last 400 local days, the active minutes of
//! each of the ten categories and which of the five day parts had them. Its
//! versioned little-endian binary form, the additive [`Delta`] a process
//! flushes, and [`ActivityState::merge`]. Same rules as `meowpuut-pets`'s codec.
//!
//! # Binary layout (version 1, always [`STATE_BYTES`] = 12,824 bytes)
//!
//! | offset | size | field |
//! | --- | --- | --- |
//! | 0 | 2 | magic `9C C0` (not ASCII) |
//! | 2 | 1 | version (1) |
//! | 3 | 1 | reserved, 0 |
//! | 4 | 4 | epoch u32 (raised by "clear records") |
//! | 8 | 4 | floor u32: days ≤ floor were deleted ("keep the last N days") |
//! | 12 | 4 | keep revision u32 (raised by each change of the setting) |
//! | 16 | 2 | keep days u16: 0 = all 400, otherwise 1–400 (the app offers 90) |
//! | 18 | 2 | reserved, 0 |
//! | 20 | 12800 | 400 days × 32 bytes, slot `day % 400` |
//! | 12820 | 4 | FNV-1a 32 of bytes 0..12820 |
//!
//! A day (32 bytes): local day index u32 (0 = empty slot), active minutes u16
//! × 10 in category order (saturating), day-part bits u64 (bit `5 × category +
//! DayPart`, 50 bits used). A category has minutes exactly when it has a part bit.
//!
//! The length never depends on the content and nothing in it is text: no app
//! names, identifiers, window titles, addresses, song titles or timestamps.
//! `from_bytes` never panics: a wrong length, magic or checksum, or an
//! out-of-range field, is [`CodecError::Corrupt`]; another version is
//! [`CodecError::Version`]. Clients start fresh on any error ([`ActivityState::load`]).
//!
//! # Delta (version 1, [`DELTA_BYTES`] = 140 bytes)
//!
//! Magic `9C C1`, version, 0, the epoch u32, then up to [`DELTA_DAYS`] days in
//! the format above (minutes *added* since the last flush), then FNV-1a 32.
//!
//! # Merge and Delta
//!
//! `merge` is a join: the higher epoch wins outright; with equal epochs the
//! keep setting with the higher revision wins (the same revision: the shorter
//! keep), the floor takes the max, the days join slot by slot (the later day
//! wins; the same day takes the max of each minute count and the OR of the part
//! bits), and days at or below the floor are dropped. It is commutative,
//! associative and idempotent.
//!
//! Max alone would lose minutes counted by two processes at once, so a flush
//! is: lock the file, read it, `apply_delta` the minutes this process added
//! since its last flush, `merge` this process's state, write a temporary file,
//! rename, then `merge` the result back into the live state.

use crate::{Category, DayPart, CATEGORIES};

/// Current format version.
pub const VERSION: u8 = 1;
/// Days kept in the ring.
pub const DAYS: usize = 400;
/// Serialized state length (version 1).
pub const STATE_BYTES: usize = 12_824;
/// Days a delta carries.
pub const DELTA_DAYS: usize = 4;
/// Serialized delta length (version 1).
pub const DELTA_BYTES: usize = 140;
/// The shorter retention the app offers ("只留近 90 天").
pub const KEEP_90: u16 = 90;

const STATE_MAGIC: [u8; 2] = [0x9C, 0xC0];
const DELTA_MAGIC: [u8; 2] = [0x9C, 0xC1];
const HEADER: usize = 20;
const DAY_BYTES: usize = 32;
const PART_MASK: u8 = 0b1_1111;
const PARTS_USED: u64 = (1 << (5 * CATEGORIES)) - 1;

const _: () = assert!(HEADER + DAYS * DAY_BYTES + 4 == STATE_BYTES);
const _: () = assert!(8 + DELTA_DAYS * DAY_BYTES + 4 == DELTA_BYTES);
const _: () = assert!(STATE_BYTES <= 13 * 1024, "well under 16 KB");

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CodecError {
    /// Wrong length, magic or checksum, or a field out of range.
    Corrupt,
    /// A version this build does not know.
    Version(u8),
}

/// One local day: active minutes and day-part bits per category.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Day {
    /// Local day index (days since 1970-01-01 in the device's time zone); 0 = empty.
    pub day: u32,
    /// Active minutes by `Category as usize`.
    pub minutes: [u16; CATEGORIES],
    /// Day parts with activity by category, `1 << DayPart`.
    pub parts: [u8; CATEGORIES],
}

impl Day {
    pub const fn is_empty(&self) -> bool {
        self.day == 0
    }

    pub fn minutes_of(&self, category: Category) -> u16 {
        self.minutes[category.index()]
    }

    /// All categories' minutes (saturating).
    pub fn total(&self) -> u32 {
        self.minutes.iter().map(|&m| u32::from(m)).sum()
    }

    const fn empty(day: u32) -> Self {
        Self { day, minutes: [0; CATEGORIES], parts: [0; CATEGORIES] }
    }

    /// Lattice join: the later day wins; the same day takes max / OR.
    fn join(self, other: Self) -> Self {
        match self.day.cmp(&other.day) {
            core::cmp::Ordering::Greater => self,
            core::cmp::Ordering::Less => other,
            core::cmp::Ordering::Equal => {
                let mut out = self;
                for c in 0..CATEGORIES {
                    out.minutes[c] = self.minutes[c].max(other.minutes[c]);
                    out.parts[c] = self.parts[c] | other.parts[c];
                }
                out
            }
        }
    }

    /// Adds another record of the same day.
    fn add(&mut self, other: &Self) {
        for c in 0..CATEGORIES {
            self.minutes[c] = self.minutes[c].saturating_add(other.minutes[c]);
            self.parts[c] |= other.parts[c] & PART_MASK;
        }
    }

    fn valid(&self) -> bool {
        if self.day == 0 {
            return *self == Self::default();
        }
        (0..CATEGORIES).all(|c| self.parts[c] <= PART_MASK && (self.minutes[c] == 0) == (self.parts[c] == 0))
    }

    fn packed_parts(&self) -> u64 {
        (0..CATEGORIES).fold(0u64, |acc, c| acc | (u64::from(self.parts[c] & PART_MASK) << (5 * c)))
    }

    fn write(&self, w: &mut Writer<'_>) {
        w.u32(self.day);
        for m in self.minutes {
            w.u16(m);
        }
        w.u64(self.packed_parts());
    }

    fn read(r: &mut Reader<'_>) -> Option<Self> {
        let day = r.u32();
        let mut minutes = [0u16; CATEGORIES];
        for m in &mut minutes {
            *m = r.u16();
        }
        let packed = r.u64();
        if packed & !PARTS_USED != 0 {
            return None;
        }
        let parts = core::array::from_fn(|c| ((packed >> (5 * c)) as u8) & PART_MASK);
        let d = Self { day, minutes, parts };
        d.valid().then_some(d)
    }
}

/// The "keep the last N days" setting with its revision.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
pub struct Keep {
    /// 0 = everything the ring holds (400 days); otherwise 1–400.
    pub days: u16,
    /// Raised by every change; the higher revision wins a merge.
    pub rev: u32,
}

impl Keep {
    const fn span(self) -> u16 {
        if self.days == 0 {
            DAYS as u16
        } else {
            self.days
        }
    }

    /// Higher revision wins; the same revision keeps the shorter span (the
    /// more private choice). A total order, so the join is a max.
    fn join(self, other: Self) -> Self {
        match self.rev.cmp(&other.rev) {
            core::cmp::Ordering::Greater => self,
            core::cmp::Ordering::Less => other,
            core::cmp::Ordering::Equal if other.span() < self.span() => other,
            core::cmp::Ordering::Equal if other.span() == self.span() => Self { days: self.days.min(other.days), rev: self.rev },
            core::cmp::Ordering::Equal => self,
        }
    }
}

/// Everything persisted; see the module documentation.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ActivityState {
    epoch: u32,
    floor: u32,
    keep: Keep,
    slots: [Day; DAYS],
}

impl Default for ActivityState {
    fn default() -> Self {
        Self { epoch: 0, floor: 0, keep: Keep::default(), slots: [Day::default(); DAYS] }
    }
}

/// Minutes added by one process since its last flush. Applying it adds.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Delta {
    /// Epoch of the state the minutes were counted on.
    pub epoch: u32,
    /// Up to [`DELTA_DAYS`] days (day 0: unused).
    pub days: [Day; DELTA_DAYS],
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.days.iter().all(Day::is_empty)
    }

    /// Adds `minutes` to one cell. When all entries hold other days, the oldest
    /// is dropped: its minutes stay in the live state and reach the file
    /// through `merge` (only a simultaneous count of the same cell elsewhere
    /// can then be lost).
    pub fn add(&mut self, day: u32, category: Category, part: DayPart, minutes: u16) {
        if day == 0 || minutes == 0 {
            return;
        }
        let i = match self.days.iter().position(|d| d.day == day) {
            Some(i) => i,
            None => {
                let i = (0..DELTA_DAYS).min_by_key(|&i| (self.days[i].day != 0, self.days[i].day)).unwrap_or(0);
                if self.days[i].day > day {
                    return;
                }
                self.days[i] = Day::empty(day);
                i
            }
        };
        let d = &mut self.days[i];
        d.minutes[category.index()] = d.minutes[category.index()].saturating_add(minutes);
        d.parts[category.index()] |= part.bit();
    }
}

impl ActivityState {
    /// Parses stored bytes; any error yields a fresh state.
    pub fn load(bytes: &[u8]) -> Self {
        Self::from_bytes(bytes).unwrap_or_default()
    }

    pub const fn epoch(&self) -> u32 {
        self.epoch
    }

    /// Days at or below this were deleted by the keep setting.
    pub const fn floor(&self) -> u32 {
        self.floor
    }

    pub const fn keep(&self) -> Keep {
        self.keep
    }

    /// The record of `day`, if the ring still holds it.
    pub fn get(&self, day: u32) -> Option<Day> {
        let d = self.slots[day as usize % DAYS];
        (day != 0 && d.day == day).then_some(d)
    }

    /// Non-empty days, oldest first.
    pub fn days(&self) -> impl Iterator<Item = Day> + '_ {
        let mut start = 0;
        let mut latest = 0;
        for (i, d) in self.slots.iter().enumerate() {
            if d.day > latest {
                latest = d.day;
                start = i;
            }
        }
        // The slot after the latest day holds the oldest kept day.
        (1..=DAYS).map(move |k| self.slots[(start + k) % DAYS]).filter(|d| !d.is_empty())
    }

    pub fn len(&self) -> usize {
        self.slots.iter().filter(|d| !d.is_empty()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Adds minutes to one cell (what the tracker does). Ignored for day 0,
    /// at or below the floor, or when the slot holds a later day.
    pub fn add(&mut self, day: u32, category: Category, part: DayPart, minutes: u16) {
        let mut one = Day::empty(day);
        one.minutes[category.index()] = minutes;
        one.parts[category.index()] = part.bit();
        if minutes > 0 {
            self.add_day(&one);
        }
    }

    fn add_day(&mut self, d: &Day) {
        if d.day == 0 || d.day <= self.floor || !d.valid() {
            return;
        }
        let slot = &mut self.slots[d.day as usize % DAYS];
        if slot.day > d.day {
            return;
        }
        if slot.day < d.day {
            *slot = Day::empty(d.day);
        }
        slot.add(d);
    }

    /// Sets "keep the last `days` days" (0 = all 400; at most 400) and prunes
    /// against `today`. Returns false (nothing changed) for more than 400.
    pub fn set_keep_days(&mut self, days: u16, today: u32) -> bool {
        if usize::from(days) > DAYS {
            return false;
        }
        self.keep = Keep { days, rev: self.keep.rev.wrapping_add(1).max(1) };
        self.prune(today);
        true
    }

    /// Applies the keep setting: with "keep N days", days before `today − N + 1`
    /// are deleted for good (the floor rises, so merges cannot bring them back).
    pub fn prune(&mut self, today: u32) {
        if self.keep.days == 0 || today == 0 {
            return;
        }
        let floor = today.saturating_sub(u32::from(self.keep.days));
        if floor > self.floor {
            self.floor = floor;
            self.apply_floor();
        }
    }

    fn apply_floor(&mut self) {
        let floor = self.floor;
        for slot in &mut self.slots {
            if slot.day != 0 && slot.day <= floor {
                *slot = Day::default();
            }
        }
    }

    /// Join with another copy; see the module documentation.
    pub fn merge(&mut self, other: &Self) {
        if other.epoch > self.epoch {
            *self = other.clone();
            return;
        }
        if other.epoch < self.epoch {
            return;
        }
        self.keep = self.keep.join(other.keep);
        self.floor = self.floor.max(other.floor);
        for (mine, theirs) in self.slots.iter_mut().zip(other.slots.iter()) {
            *mine = mine.join(*theirs);
        }
        self.apply_floor();
    }

    /// Adds a flushed delta. A delta from an older epoch (counted before the
    /// records were cleared) is dropped; one from a newer epoch starts over
    /// (keeping the keep setting).
    pub fn apply_delta(&mut self, delta: &Delta) {
        if delta.epoch < self.epoch {
            return;
        }
        if delta.epoch > self.epoch {
            *self = Self { epoch: delta.epoch, keep: self.keep, ..Self::default() };
        }
        for d in &delta.days {
            self.add_day(d);
        }
    }

    /// Clears every day and raises the epoch so other processes' older copies
    /// cannot bring them back through `merge`. The keep setting stays.
    pub fn clear(&mut self) {
        *self = Self { epoch: self.epoch.wrapping_add(1).max(1), keep: self.keep, ..Self::default() };
    }

    pub fn to_bytes(&self) -> [u8; STATE_BYTES] {
        let mut out = [0u8; STATE_BYTES];
        let mut w = Writer { buf: &mut out, at: 0 };
        w.bytes(&STATE_MAGIC);
        w.u8(VERSION);
        w.u8(0);
        w.u32(self.epoch);
        w.u32(self.floor);
        w.u32(self.keep.rev);
        w.u16(self.keep.days);
        w.u16(0);
        for d in &self.slots {
            d.write(&mut w);
        }
        let sum = fnv1a(&w.buf[..STATE_BYTES - 4]);
        w.u32(sum);
        debug_assert_eq!(w.at, STATE_BYTES);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CodecError> {
        let mut r = Reader::open(bytes, STATE_MAGIC, STATE_BYTES)?;
        let epoch = r.u32();
        let floor = r.u32();
        let rev = r.u32();
        let days = r.u16();
        if r.u16() != 0 || usize::from(days) > DAYS {
            return Err(CodecError::Corrupt);
        }
        let mut slots = [Day::default(); DAYS];
        for (i, slot) in slots.iter_mut().enumerate() {
            let d = Day::read(&mut r).ok_or(CodecError::Corrupt)?;
            if d.day != 0 && (d.day as usize % DAYS != i || d.day <= floor) {
                return Err(CodecError::Corrupt);
            }
            *slot = d;
        }
        Ok(Self { epoch, floor, keep: Keep { days, rev }, slots })
    }
}

impl Delta {
    pub fn to_bytes(&self) -> [u8; DELTA_BYTES] {
        let mut out = [0u8; DELTA_BYTES];
        let mut w = Writer { buf: &mut out, at: 0 };
        w.bytes(&DELTA_MAGIC);
        w.u8(VERSION);
        w.u8(0);
        w.u32(self.epoch);
        for d in &self.days {
            d.write(&mut w);
        }
        let sum = fnv1a(&w.buf[..DELTA_BYTES - 4]);
        w.u32(sum);
        debug_assert_eq!(w.at, DELTA_BYTES);
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CodecError> {
        let mut r = Reader::open(bytes, DELTA_MAGIC, DELTA_BYTES)?;
        let epoch = r.u32();
        let mut days = [Day::default(); DELTA_DAYS];
        for i in 0..DELTA_DAYS {
            let d = Day::read(&mut r).ok_or(CodecError::Corrupt)?;
            // Two entries never share a day.
            if d.day != 0 && days[..i].iter().any(|e| e.day == d.day) {
                return Err(CodecError::Corrupt);
            }
            days[i] = d;
        }
        Ok(Self { epoch, days })
    }
}

const fn fnv1a(bytes: &[u8]) -> u32 {
    let mut hash = 0x811C_9DC5u32;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u32;
        hash = hash.wrapping_mul(0x0100_0193);
        i += 1;
    }
    hash
}

struct Writer<'a> {
    buf: &'a mut [u8],
    at: usize,
}

impl Writer<'_> {
    fn bytes(&mut self, b: &[u8]) {
        self.buf[self.at..self.at + b.len()].copy_from_slice(b);
        self.at += b.len();
    }
    fn u8(&mut self, v: u8) {
        self.bytes(&[v]);
    }
    fn u16(&mut self, v: u16) {
        self.bytes(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.bytes(&v.to_le_bytes());
    }
}

/// Reads from a buffer whose length was checked up front; reads past the end
/// give zeros, so nothing here can panic.
struct Reader<'a> {
    buf: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn open(bytes: &'a [u8], magic: [u8; 2], len: usize) -> Result<Self, CodecError> {
        if bytes.len() < 4 || bytes[..2] != magic {
            return Err(CodecError::Corrupt);
        }
        if bytes[2] != VERSION {
            return Err(CodecError::Version(bytes[2]));
        }
        if bytes.len() != len || bytes[3] != 0 {
            return Err(CodecError::Corrupt);
        }
        let stored = u32::from_le_bytes([bytes[len - 4], bytes[len - 3], bytes[len - 2], bytes[len - 1]]);
        if stored != fnv1a(&bytes[..len - 4]) {
            return Err(CodecError::Corrupt);
        }
        Ok(Self { buf: &bytes[..len - 4], at: 4 })
    }
    fn array<const N: usize>(&mut self) -> [u8; N] {
        let mut b = [0u8; N];
        if let Some(src) = self.buf.get(self.at..self.at + N) {
            b.copy_from_slice(src);
        }
        self.at += N;
        b
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.array())
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.array())
    }
    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.array())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// SplitMix64: a tiny deterministic generator for property tests.
    pub(crate) struct Gen(u64);

    impl Gen {
        pub(crate) fn new(seed: u64) -> Self {
            Self(seed)
        }
        pub(crate) fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }
        pub(crate) fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    const PARTS: [DayPart; 5] = [DayPart::Dawn, DayPart::Day, DayPart::Evening, DayPart::Night, DayPart::LateNight];

    fn cell(g: &mut Gen) -> (Category, DayPart, u16) {
        (Category::ALL[g.below(10) as usize], PARTS[g.below(5) as usize], 1 + g.below(300) as u16)
    }

    /// Small ranges so that equal epochs, equal days and shared slots are common.
    fn state(g: &mut Gen) -> ActivityState {
        let mut s = ActivityState { epoch: g.below(2) as u32, ..ActivityState::default() };
        if g.below(3) == 0 {
            s.keep = Keep { days: [0, 90, 30][g.below(3) as usize], rev: g.below(3) as u32 };
        }
        for _ in 0..g.below(60) {
            let day = 20_000 + g.below(900) as u32;
            let (c, p, m) = cell(g);
            s.add(day, c, p, m);
        }
        if g.below(3) == 0 {
            s.floor = 20_000 + g.below(500) as u32;
            s.apply_floor();
        }
        s
    }

    fn delta(g: &mut Gen) -> Delta {
        let mut d = Delta { epoch: g.below(2) as u32, ..Delta::default() };
        for _ in 0..g.below(12) {
            let day = 20_000 + g.below(900) as u32;
            let (c, p, m) = cell(g);
            d.add(day, c, p, m);
        }
        d
    }

    fn merged(a: &ActivityState, b: &ActivityState) -> ActivityState {
        let mut out = a.clone();
        out.merge(b);
        out
    }

    #[test]
    fn sizes_are_fixed_and_small() {
        assert_eq!(ActivityState::default().to_bytes().len(), 12_824);
        assert_eq!(Delta::default().to_bytes().len(), 140);
        const _: () = assert!(STATE_BYTES < 16 * 1024 * 4 / 5);
    }

    #[test]
    fn merge_is_commutative_associative_and_idempotent() {
        let mut g = Gen::new(0xC0FFEE);
        for _ in 0..1500 {
            let (a, b, c) = (state(&mut g), state(&mut g), state(&mut g));
            assert_eq!(merged(&a, &b), merged(&b, &a));
            assert_eq!(merged(&merged(&a, &b), &c), merged(&a, &merged(&b, &c)));
            assert_eq!(merged(&a, &a), a);
            let ab = merged(&a, &b);
            assert_eq!(merged(&ab, &b), ab, "absorbs a repeated merge");
            if a.epoch == ab.epoch {
                for d in ab.days() {
                    if let Some(old) = a.get(d.day) {
                        assert!(d.minutes.iter().zip(old.minutes).all(|(n, o)| *n >= o), "never lowers a cell");
                    }
                }
            }
        }
    }

    #[test]
    fn bytes_round_trip_and_merge_commutes_with_the_codec() {
        let mut g = Gen::new(42);
        for _ in 0..500 {
            let (a, b) = (state(&mut g), state(&mut g));
            let bytes = a.to_bytes();
            assert_eq!(ActivityState::from_bytes(&bytes), Ok(a.clone()));
            let ab = merged(&ActivityState::load(&a.to_bytes()), &ActivityState::load(&b.to_bytes()));
            assert_eq!(ab, merged(&a, &b));
            let d = delta(&mut g);
            assert_eq!(Delta::from_bytes(&d.to_bytes()), Ok(d));
        }
    }

    /// Two processes flushing deltas against one file: the minutes add up, in
    /// either flush order.
    #[test]
    fn deltas_from_two_processes_add_up_in_any_order() {
        let mut g = Gen::new(7);
        for _ in 0..500 {
            let base = ActivityState { epoch: 0, floor: 0, ..state(&mut g) };
            let (mut d1, mut d2) = (delta(&mut g), delta(&mut g));
            d1.epoch = 0;
            d2.epoch = 0;
            let mut x = base.clone();
            x.apply_delta(&d1);
            x.apply_delta(&d2);
            let mut y = base.clone();
            y.apply_delta(&d2);
            y.apply_delta(&d1);
            assert_eq!(x, y);
            // A day both deltas carry, kept in its slot, holds the sum.
            for e in d1.days.iter().filter(|e| e.day != 0) {
                let Some(got) = x.get(e.day) else { continue };
                let other = d2.days.iter().find(|f| f.day == e.day).copied().unwrap_or_default();
                let before = base.get(e.day).unwrap_or_default();
                for c in 0..CATEGORIES {
                    let want = u32::from(before.minutes[c]) + u32::from(e.minutes[c]) + u32::from(other.minutes[c]);
                    assert_eq!(u32::from(got.minutes[c]), want.min(u32::from(u16::MAX)));
                }
            }
        }
    }

    #[test]
    fn flush_protocol_keeps_both_processes_minutes() {
        let mut disk = ActivityState::default();
        let (mut a, mut b) = (disk.clone(), disk.clone());
        let (mut da, mut db) = (Delta::default(), Delta::default());
        for (s, d, c, p, m) in [
            (&mut a, &mut da, Category::Code, DayPart::Day, 25),
            (&mut b, &mut db, Category::Code, DayPart::Night, 10),
        ] {
            s.add(20_000, c, p, m);
            d.add(20_000, c, p, m);
        }
        b.add(20_001, Category::Media, DayPart::Dawn, 3);
        db.add(20_001, Category::Media, DayPart::Dawn, 3);
        for (live, d) in [(&mut a, da), (&mut b, db)] {
            disk.apply_delta(&d);
            disk.merge(live);
            live.merge(&disk);
        }
        let day = disk.get(20_000).unwrap();
        assert_eq!(day.minutes_of(Category::Code), 35);
        assert_eq!(day.parts[Category::Code.index()], DayPart::Day.bit() | DayPart::Night.bit());
        assert_eq!(disk.get(20_001).unwrap().minutes_of(Category::Media), 3);
        assert_eq!(b, disk);
        assert_eq!(disk.days().map(|d| d.day).collect::<Vec<_>>(), [20_000, 20_001]);
    }

    #[test]
    fn delta_keeps_four_days_and_drops_the_oldest() {
        let mut d = Delta::default();
        assert!(d.is_empty());
        for day in [10, 11, 12, 13, 14] {
            d.add(day, Category::Web, DayPart::Day, 2);
        }
        let mut days: Vec<u32> = d.days.iter().map(|e| e.day).collect();
        days.sort_unstable();
        assert_eq!(days, [11, 12, 13, 14]);
        d.add(9, Category::Web, DayPart::Day, 2);
        assert!(d.days.iter().all(|e| e.day != 9), "an older day than all four is dropped");
        d.add(0, Category::Web, DayPart::Day, 2);
        d.add(14, Category::Web, DayPart::Day, 0);
        assert_eq!(d.days.iter().find(|e| e.day == 14).unwrap().minutes_of(Category::Web), 2);
        // Two entries of the same day are corrupt.
        let mut twice = Delta::default();
        twice.days[0] = Day { day: 5, ..Day::default() };
        twice.days[1] = Day { day: 5, ..Day::default() };
        assert_eq!(Delta::from_bytes(&twice.to_bytes()), Err(CodecError::Corrupt));
    }

    #[test]
    fn clear_wins_over_older_copies_and_keeps_the_setting() {
        let mut g = Gen::new(9);
        let mut old = state(&mut g);
        old.epoch = 1;
        old.set_keep_days(KEEP_90, 20_900);
        let mut cleared = old.clone();
        cleared.clear();
        assert_eq!(cleared.epoch(), 2);
        assert!(cleared.is_empty());
        assert_eq!(cleared.keep().days, KEEP_90);
        assert_eq!(merged(&cleared, &old), cleared);
        assert_eq!(merged(&old, &cleared), cleared);
        let mut d = delta(&mut g);
        d.epoch = 1;
        let mut after = cleared.clone();
        after.apply_delta(&d);
        assert_eq!(after, cleared, "a delta from before the clear is dropped");
        // A newer-epoch delta starts over, keeping the setting.
        d.epoch = 5;
        after.apply_delta(&d);
        assert_eq!(after.epoch(), 5);
        assert_eq!(after.keep().days, KEEP_90);
    }

    #[test]
    fn keep_90_days_prunes_for_good() {
        let mut s = ActivityState::default();
        for day in 20_000..20_400 {
            s.add(day, Category::Write, DayPart::Day, 5);
        }
        assert_eq!(s.len(), 400);
        let old = s.clone();
        assert!(s.set_keep_days(KEEP_90, 20_399));
        assert_eq!(s.len(), 90);
        assert_eq!(s.days().next().unwrap().day, 20_310);
        assert_eq!(s.floor(), 20_309);
        // An older copy cannot bring the deleted days back.
        let back = merged(&s, &old);
        assert_eq!(back.len(), 90);
        assert_eq!(back, merged(&old, &s));
        // Minutes for a deleted day are ignored.
        s.add(20_100, Category::Write, DayPart::Day, 5);
        assert_eq!(s.get(20_100), None);
        // The next day moves the window on.
        s.add(20_400, Category::Code, DayPart::Night, 1);
        s.prune(20_400);
        assert_eq!(s.len(), 90);
        assert_eq!(s.get(20_310), None);
        // Back to "all": nothing returns, new days are kept.
        assert!(s.set_keep_days(0, 20_400));
        assert_eq!(s.len(), 90);
        assert!(!s.set_keep_days(401, 20_400));
        assert_eq!(s.keep().days, 0);
        // The same revision: the shorter keep wins either way.
        let a = Keep { days: 0, rev: 3 };
        let b = Keep { days: 90, rev: 3 };
        assert_eq!(a.join(b), b);
        assert_eq!(b.join(a), b);
        assert_eq!(Keep { days: 0, rev: 4 }.join(b).days, 0);
    }

    #[test]
    fn ring_holds_the_last_400_days_in_order() {
        let mut s = ActivityState::default();
        for day in 20_000..20_500 {
            s.add(day, Category::Chat, DayPart::Evening, 1);
        }
        assert_eq!(s.len(), DAYS);
        assert_eq!(s.days().map(|d| d.day).collect::<Vec<_>>(), (20_100..20_500).collect::<Vec<_>>());
        s.add(20_099, Category::Chat, DayPart::Evening, 9);
        assert_eq!(s.get(20_099), None, "an older day never overwrites a newer one");
        s.add(20_499, Category::Chat, DayPart::Dawn, u16::MAX);
        let d = s.get(20_499).unwrap();
        assert_eq!(d.minutes_of(Category::Chat), u16::MAX, "saturates");
        assert_eq!(d.parts[Category::Chat.index()], DayPart::Evening.bit() | DayPart::Dawn.bit());
        assert_eq!(d.total(), u32::from(u16::MAX));
    }

    #[test]
    fn from_bytes_never_panics_on_truncated_random_or_flipped_bytes() {
        let mut g = Gen::new(1234);
        let good = state(&mut g).to_bytes();
        for len in (0..good.len()).step_by(7).chain([STATE_BYTES - 1]) {
            assert_eq!(ActivityState::from_bytes(&good[..len]), Err(CodecError::Corrupt), "truncated to {len}");
        }
        let mut longer = good.to_vec();
        longer.push(0);
        assert_eq!(ActivityState::from_bytes(&longer), Err(CodecError::Corrupt));
        for _ in 0..3_000 {
            let len = match g.below(4) {
                0 => STATE_BYTES,
                1 => DELTA_BYTES,
                _ => g.below(STATE_BYTES as u64 + 10) as usize,
            };
            let mut bytes: Vec<u8> = (0..len).map(|_| g.next() as u8).collect();
            if g.below(2) == 0 && len >= 4 {
                bytes[..4].copy_from_slice(&[0x9C, if g.below(2) == 0 { 0xC0 } else { 0xC1 }, 1, 0]);
            }
            let _ = ActivityState::from_bytes(&bytes);
            let _ = Delta::from_bytes(&bytes);
            assert!(ActivityState::load(&bytes).len() <= DAYS);
        }
        // Single flipped bits are caught by the checksum.
        let mut flipped = good;
        for i in 0..STATE_BYTES {
            for bit in [0, 3, 7] {
                flipped[i] ^= 1 << bit;
                assert!(ActivityState::from_bytes(&flipped).is_err(), "byte {i} bit {bit}");
                flipped[i] ^= 1 << bit;
            }
        }
        assert!(ActivityState::from_bytes(&flipped).is_ok());
    }

    /// A valid checksum over an out-of-range field is still corrupt.
    #[test]
    fn range_checks_behind_the_checksum() {
        fn reseal(mut b: Vec<u8>) -> Vec<u8> {
            let n = b.len();
            let sum = fnv1a(&b[..n - 4]);
            b[n - 4..].copy_from_slice(&sum.to_le_bytes());
            b
        }
        let mut s = ActivityState::default();
        s.add(20_001, Category::Learn, DayPart::Day, 4);
        let good = s.to_bytes().to_vec();
        let slot = HEADER + (20_001 % DAYS) * DAY_BYTES;
        type Change = Box<dyn Fn(&mut Vec<u8>)>;
        let cases: Vec<(&str, Change)> = vec![
            ("reserved byte", Box::new(|b| b[18] = 1)),
            ("keep over 400", Box::new(|b| b[16..18].copy_from_slice(&401u16.to_le_bytes()))),
            ("day in the wrong slot", Box::new(move |b| b[slot..slot + 4].copy_from_slice(&20_002u32.to_le_bytes()))),
            ("day at the floor", Box::new(|b| b[8..12].copy_from_slice(&20_001u32.to_le_bytes()))),
            ("minutes without a part", Box::new(move |b| b[slot + 4] = 9)),
            ("unused part bits", Box::new(move |b| b[slot + 31] = 0x80)),
            ("an empty slot with data", Box::new(move |b| b[slot + DAY_BYTES + 5] = 1)),
        ];
        for (what, change) in cases {
            let mut b = good.clone();
            change(&mut b);
            assert_eq!(ActivityState::from_bytes(&reseal(b)), Err(CodecError::Corrupt), "{what}");
        }
        assert!(ActivityState::from_bytes(&reseal(good)).is_ok());
    }

    #[test]
    fn unknown_version_starts_fresh() {
        let mut bytes = ActivityState { epoch: 3, ..ActivityState::default() }.to_bytes();
        bytes[2] = 2;
        assert_eq!(ActivityState::from_bytes(&bytes), Err(CodecError::Version(2)));
        assert_eq!(ActivityState::from_bytes(&bytes[..10]), Err(CodecError::Version(2)));
        assert_eq!(ActivityState::load(&bytes), ActivityState::default());
        let mut d = Delta::default().to_bytes();
        d[2] = 9;
        assert_eq!(Delta::from_bytes(&d), Err(CodecError::Version(9)));
    }
}
