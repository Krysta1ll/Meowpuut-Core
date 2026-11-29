//! Steam achievement rules, as static data ([`TABLE`]) plus pure evaluation ([`evaluate`]).
//!
//! ```
//! use std::collections::BTreeSet;
//! use meowpuut_pets::achievements::{evaluate, Progress, TABLE};
//! use meowpuut_pets::codec::PetState;
//!
//! assert_eq!(TABLE.len(), 82);
//! let mut p = Progress { meow_chars: 2_000_000, ..Progress::default() };
//! let got = evaluate(&PetState::default(), &p, &BTreeSet::new());
//! assert!(got.iter().any(|u| u.api == "CHARS_2M"));
//! assert!(!got.iter().any(|u| u.api == "CHARS_3M"));
//! ```

use std::collections::BTreeSet;

use crate::book::size_band;
use crate::codec::PetState;
use crate::moments::DayPart;
use crate::Pet;

#[path = "achievements_table.rs"]
mod achievements_table;

pub use achievements_table::TABLE;

/// Place indexes for [`Progress::places`] (bit `1 << index`).
pub mod place {
    pub const FIELD: u8 = 0;
    pub const SEA: u8 = 1;
    pub const STREET: u8 = 2;
    pub const BAMBOO: u8 = 3;
    pub const SNOW: u8 = 4;
    pub const MOON: u8 = 5;
    pub const FUJI: u8 = 6;
    pub const HONG_KONG: u8 = 7;
    pub const VOLCANO: u8 = 8;
    pub const DESERT: u8 = 9;
    pub const MAPLE: u8 = 10;
    pub const LUNAR: u8 = 11;
    /// Number of places.
    pub const COUNT: u8 = 12;
    /// All twelve bits.
    pub const ALL: u16 = (1 << COUNT) - 1;
}

/// Facts the ledger does not hold. Every field only grows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Progress {
    /// Bitset of places reached ([`place`]).
    pub places: u16,
    /// Distinct festivals met, any festival, any year.
    pub festivals: u32,
    /// Lifetime days together (typed or >=30 active minutes). Optional; the book is used if larger.
    pub lifetime_days: u32,
    /// Largest real graphemes in one day. Optional; the book band is used too (up to 4000).
    pub max_day_graphemes: u32,
    /// Lifetime days reaching at least 1,500 real graphemes (band 3+). Optional; the book is used if larger.
    pub peak_days_1500: u32,
    /// Lifetime days reaching at least 4,000 real graphemes (band 4). Optional; the book is used if larger.
    pub snow_peaks_4000: u32,
    /// Unified cumulative meow-units (`max(real_chars, active_minutes * 6)`) for `CHARS_*` and `MASTER`.
    /// Never affects single-day peak achievements (`DAYS_PEAK_*`, `PEAK_DAYS_10`, `SNOW_PEAKS_*`).
    pub meow_chars: u64,
    /// Times a cat went out onto the desktop.
    pub outings: u32,
    /// Purrs, lifetime. Today's `daily.purrs` also counts.
    pub purrs: u32,
    /// Rides on the window edge.
    pub rides: u32,
    /// Times the user caught a falling cat.
    pub caught: u32,
    /// Times the user was found in hide and seek.
    pub found: u32,
    /// Times a cat stood on a window's upper edge.
    pub roof: u32,
    /// Steps walked beside the user.
    pub steps: u64,
    /// Nose touches.
    pub nose: u32,
    /// Times a cat moved house.
    pub moved: u32,
    /// `duo_cuddle` played. Counted already, gated until the pose ships ([`Def::enabled`]).
    pub cuddles: u32,
    /// A cat was dressed in a festival outfit.
    pub outfits: u32,
    /// The user cut a scroll section and shared it.
    pub scroll_shares: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Cond {
    Chars(u64),
    Days(u32),
    PeakDay(u32),
    PeakDays1500(u32),
    SnowPeaks4000(u32),
    Place(u8),
    AllPlaces,
    Festivals(u32),
    MimimoPets(u64),
    MomoPets(u64),
    BothPets(u64),
    BondLevel(u8, u8),
    Plays(u64),
    Falls(u64),
    Outings(u32),
    Purr(u32),
    Ride(u32),
    Caught(u32),
    Found(u32),
    Roof(u32),
    Steps(u64),
    Nose(u32),
    Moved,
    Cuddle,
    Outfit,
    Scroll(u32),
    Master,
    DawnDay,
    LateNightDay,
}

/// One achievement definition.
#[derive(Clone, Copy, Debug)]
pub struct Def {
    /// Stable Steamworks API name.
    pub api: &'static str,
    pub zh_hant: &'static str,
    pub zh_hans: &'static str,
    pub desc_hant: &'static str,
    pub desc_hans: &'static str,
    /// Hidden until unlocked.
    pub hidden: bool,
    /// False: local only, never sent to Steam.
    pub steam: bool,
    /// False: listed, but never unlocks.
    pub enabled: bool,
    pub(crate) cond: Cond,
}

/// A newly unlocked achievement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Unlock {
    pub api: &'static str,
    /// Send to Steam (false: keep on the device).
    pub steam: bool,
}

fn pets(state: &PetState, i: usize) -> u64 {
    let c = if i == 0 { state.snapshot.mimimo } else { state.snapshot.momo };
    c.pets
}

fn effective_chars(state: &PetState, p: &Progress) -> u64 {
    state.snapshot.committed_graphemes.max(p.meow_chars)
}

fn days(state: &PetState, p: &Progress) -> u64 {
    (state.book.len() as u64).max(u64::from(p.lifetime_days))
}

fn peak_day(state: &PetState, p: &Progress, threshold: u32) -> bool {
    if p.max_day_graphemes >= threshold || state.daily.graphemes >= threshold {
        return true;
    }
    threshold <= 4_000 && state.book.marks().any(|m| m.size >= size_band(threshold))
}

fn count_band_days(state: &PetState, min_band: u8, persisted: u32) -> u32 {
    let in_book = state.book.marks().filter(|m| m.size >= min_band).count();
    (u32::try_from(in_book).unwrap_or(u32::MAX)).max(persisted)
}

fn part_seen(state: &PetState, part: DayPart) -> bool {
    state.book.marks().any(|m| m.part & part.bit() != 0)
}

fn bond_met(state: &PetState, who: u8, level: u8) -> bool {
    let m = state.snapshot.progress(Pet::Mimimo).level;
    let o = state.snapshot.progress(Pet::Momo).level;
    match who {
        0 => m >= level,
        1 => o >= level,
        _ => m >= level && o >= level,
    }
}

fn met(cond: Cond, state: &PetState, p: &Progress) -> bool {
    match cond {
        Cond::Chars(n) => effective_chars(state, p) >= n,
        Cond::Days(n) => days(state, p) >= u64::from(n),
        Cond::PeakDay(n) => peak_day(state, p, n),
        Cond::PeakDays1500(n) => count_band_days(state, size_band(1_500), p.peak_days_1500) >= n,
        Cond::SnowPeaks4000(n) => count_band_days(state, size_band(4_000), p.snow_peaks_4000) >= n,
        Cond::Place(i) => i < place::COUNT && p.places & (1 << i) != 0,
        Cond::AllPlaces => p.places & place::ALL == place::ALL,
        Cond::Festivals(n) => p.festivals >= n,
        Cond::MimimoPets(n) => pets(state, 0) >= n,
        Cond::MomoPets(n) => pets(state, 1) >= n,
        Cond::BothPets(n) => pets(state, 0) >= n && pets(state, 1) >= n,
        Cond::BondLevel(who, lvl) => bond_met(state, who, lvl),
        Cond::Plays(n) => state.snapshot.mimimo.plays.saturating_add(state.snapshot.momo.plays) >= n,
        Cond::Falls(n) => state.snapshot.mimimo.falls.saturating_add(state.snapshot.momo.falls) >= n,
        Cond::Outings(n) => p.outings >= n,
        Cond::Purr(n) => p.purrs >= n || (n == 1 && state.daily.purrs.iter().any(|&c| c > 0)),
        Cond::Ride(n) => p.rides >= n,
        Cond::Caught(n) => p.caught >= n,
        Cond::Found(n) => p.found >= n,
        Cond::Roof(n) => p.roof >= n,
        Cond::Steps(n) => p.steps >= n,
        Cond::Nose(n) => p.nose >= n,
        Cond::Moved => p.moved >= 1,
        Cond::Cuddle => p.cuddles >= 1,
        Cond::Outfit => p.outfits >= 1,
        Cond::Scroll(n) => p.scroll_shares >= n,
        Cond::Master => {
            effective_chars(state, p) >= 1_000_000
                && days(state, p) >= 100
                && (p.places & place::ALL == place::ALL)
                && bond_met(state, 2, 100)
        }
        Cond::DawnDay => part_seen(state, DayPart::Dawn),
        Cond::LateNightDay => part_seen(state, DayPart::LateNight),
    }
}

/// Achievements newly unlocked by this state, in table order. Names in `already` and disabled entries are skipped.
pub fn evaluate(state: &PetState, progress: &Progress, already: &BTreeSet<&str>) -> Vec<Unlock> {
    TABLE
        .iter()
        .filter(|d| d.enabled && !already.contains(d.api) && met(d.cond, state, progress))
        .map(|d| Unlock { api: d.api, steam: d.steam })
        .collect()
}

fn esc(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// The table as JSON, for Steamworks upload and store copy (`tests/achievements-table.json`).
pub fn table_json() -> String {
    let rows: Vec<String> = TABLE
        .iter()
        .map(|d| {
            format!(
                "  {{\"api\": \"{}\", \"zh_hant\": \"{}\", \"zh_hans\": \"{}\", \"desc_hant\": \"{}\", \"desc_hans\": \"{}\", \"hidden\": {}, \"steam\": {}, \"enabled\": {}}}",
                esc(d.api), esc(d.zh_hant), esc(d.zh_hans), esc(d.desc_hant), esc(d.desc_hans), d.hidden, d.steam, d.enabled
            )
        })
        .collect();
    format!("[\n{}\n]\n", rows.join(",\n"))
}

#[cfg(test)]
#[path = "achievements_tests.rs"]
mod tests;
