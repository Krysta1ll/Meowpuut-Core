//! C ABI of the Steam achievement table and its evaluation
//! (`mp_achievements_*`, see the desk block of `include/meowpuut.h`).
//!
//! The table is static data: every string pointer stays valid for the life of
//! the process and is NUL-terminated UTF-8. Evaluation is pure; every function
//! is thread-safe except that `mp_achievements_evaluate` reads the caller's
//! `MPPets` state, which must not be mutated concurrently.

use std::collections::BTreeSet;
use std::ffi::{c_char, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::OnceLock;

use meowpuut_pets::achievements::{evaluate, Progress, TABLE};

use crate::pets::MPPets;

/// `MPAchievement::flags`: hidden until unlocked.
pub const MP_ACH_HIDDEN: u32 = 1;
/// Send to Steamworks (clear: keep on the device).
pub const MP_ACH_STEAM: u32 = 2;
/// Listed and able to unlock (clear: listed only).
pub const MP_ACH_ENABLED: u32 = 4;

/// Most `already` names considered by one evaluation.
pub const MP_ACH_MAX_ALREADY: usize = 1024;

/// One table entry (48 bytes on 64-bit targets). Strings are static.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MPAchievement {
    /// Stable Steamworks API name.
    pub api: *const c_char,
    /// Name, Traditional Chinese.
    pub zh_hant: *const c_char,
    /// Name, Simplified Chinese.
    pub zh_hans: *const c_char,
    /// Description, Traditional Chinese.
    pub desc_hant: *const c_char,
    /// Description, Simplified Chinese.
    pub desc_hans: *const c_char,
    /// `MP_ACH_HIDDEN` | `MP_ACH_STEAM` | `MP_ACH_ENABLED`.
    pub flags: u32,
    /// 0.
    pub reserved: u32,
}

/// Facts the ledger does not hold (72 bytes). Every field only grows.
/// Mirrors `meowpuut_pets::achievements::Progress`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MPAchievementProgress {
    /// Steps walked beside the user, lifetime.
    pub steps: u64,
    /// Bitset of places reached (bit 0..11, the 字景 scene order); higher bits are ignored.
    pub places: u32,
    /// Distinct festivals met.
    pub festivals: u32,
    /// Lifetime days with typing.
    pub lifetime_days: u32,
    /// Largest graphemes in one day.
    pub max_day_graphemes: u32,
    /// Times a cat went out onto the desktop.
    pub outings: u32,
    /// Purrs, lifetime.
    pub purrs: u32,
    /// Rides on a window edge.
    pub rides: u32,
    /// Times the user caught a falling cat.
    pub caught: u32,
    /// Times the user was found in hide and seek.
    pub found: u32,
    /// Times a cat stood on a window's upper edge.
    pub roof: u32,
    /// Nose touches.
    pub nose: u32,
    /// Times a cat moved house.
    pub moved: u32,
    /// `duo_cuddle` plays.
    pub cuddles: u32,
    /// A cat was dressed in a festival outfit.
    pub outfits: u32,
    /// Scroll sections shared.
    pub scroll_shares: u32,
    /// 0.
    pub reserved: u32,
}

const _: () = assert!(std::mem::size_of::<MPAchievementProgress>() == 72);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<MPAchievement>() == 48);

struct Strings {
    api: CString,
    zh_hant: CString,
    zh_hans: CString,
    desc_hant: CString,
    desc_hans: CString,
}

fn strings() -> &'static [Strings] {
    static CELL: OnceLock<Vec<Strings>> = OnceLock::new();
    CELL.get_or_init(|| {
        let c = |s: &str| CString::new(s).unwrap_or_default();
        TABLE
            .iter()
            .map(|d| Strings {
                api: c(d.api),
                zh_hant: c(d.zh_hant),
                zh_hans: c(d.zh_hans),
                desc_hant: c(d.desc_hant),
                desc_hans: c(d.desc_hans),
            })
            .collect()
    })
}

fn progress(p: &MPAchievementProgress) -> Progress {
    Progress {
        places: (p.places & u32::from(meowpuut_pets::achievements::place::ALL)) as u16,
        festivals: p.festivals,
        lifetime_days: p.lifetime_days,
        max_day_graphemes: p.max_day_graphemes,
        outings: p.outings,
        purrs: p.purrs,
        rides: p.rides,
        caught: p.caught,
        found: p.found,
        roof: p.roof,
        steps: p.steps,
        nose: p.nose,
        moved: p.moved,
        cuddles: p.cuddles,
        outfits: p.outfits,
        scroll_shares: p.scroll_shares,
        ..Progress::default()
    }
}

/// Number of table entries.
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_achievements_count() -> usize {
    TABLE.len()
}

/// Writes entry `index` (the fields fitting in `info_size`; at most
/// `sizeof(MPAchievement)`). Returns 1, or 0 for an out-of-range index, NULL
/// `out` or `info_size` 0 (nothing written).
///
/// # Safety
/// `out` NULL or writable for `info_size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_achievements_get(index: usize, out: *mut MPAchievement, info_size: usize) -> i32 {
    let (Some(d), Some(s)) = (TABLE.get(index), strings().get(index)) else { return 0 };
    if out.is_null() || info_size == 0 {
        return 0;
    }
    let mut flags = 0;
    for (on, bit) in [(d.hidden, MP_ACH_HIDDEN), (d.steam, MP_ACH_STEAM), (d.enabled, MP_ACH_ENABLED)] {
        if on {
            flags |= bit;
        }
    }
    let full = MPAchievement {
        api: s.api.as_ptr(),
        zh_hant: s.zh_hant.as_ptr(),
        zh_hans: s.zh_hans.as_ptr(),
        desc_hant: s.desc_hant.as_ptr(),
        desc_hans: s.desc_hans.as_ptr(),
        flags,
        reserved: 0,
    };
    let n = info_size.min(std::mem::size_of::<MPAchievement>());
    // SAFETY: `full` is a live repr(C) value, readable for `n` ≤ its size bytes.
    let src = unsafe { std::slice::from_raw_parts((&raw const full).cast::<u8>(), n) };
    // SAFETY: forwarded contract; `n` ≤ `info_size`.
    unsafe { crate::pets::write_out(src, out.cast::<u8>(), info_size) };
    1
}

/// Which achievements this state newly unlocks, as table indices in table
/// order. `already` lists the API names known to be unlocked (NULL entries and
/// invalid UTF-8 are skipped; at most `MP_ACH_MAX_ALREADY` are read).
/// `progress` NULL means all zero. Writes up to `capacity` indices to
/// `out_indices` and returns how many were unlocked in all (call with
/// `capacity` 0 to size a buffer). Disabled entries never unlock. A NULL
/// `state` returns 0.
///
/// # Safety
/// `state` NULL or a live handle; `progress` NULL or valid; `already` NULL or
/// `already_count` valid NUL-terminated strings; `out_indices` NULL or
/// writable for `capacity` u32.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_achievements_evaluate(
    state: *const MPPets,
    progress_in: *const MPAchievementProgress,
    already: *const *const c_char,
    already_count: usize,
    out_indices: *mut u32,
    capacity: usize,
) -> usize {
    // SAFETY: NULL or live per the contract.
    let Some(pets) = (unsafe { state.as_ref() }) else { return 0 };
    // SAFETY: NULL or valid per the contract.
    let prog = unsafe { progress_in.as_ref() }.map(progress).unwrap_or_default();
    let mut known: BTreeSet<&str> = BTreeSet::new();
    if !already.is_null() {
        for i in 0..already_count.min(MP_ACH_MAX_ALREADY) {
            // SAFETY: `i` < `already_count`, so the slot is inside the caller's array.
            let slot = unsafe { already.add(i) };
            // SAFETY: the slot is readable per the contract.
            let ptr = unsafe { slot.read() };
            if ptr.is_null() {
                continue;
            }
            // SAFETY: non-null and NUL-terminated per the contract.
            if let Ok(name) = unsafe { CStr::from_ptr(ptr) }.to_str() {
                known.insert(name);
            }
        }
    }
    let Ok(unlocks) = catch_unwind(AssertUnwindSafe(|| evaluate(pets.director.state(), &prog, &known))) else { return 0 };
    let mut count = 0;
    for u in &unlocks {
        let Some(index) = TABLE.iter().position(|d| d.api == u.api) else { continue };
        if !out_indices.is_null() && count < capacity {
            // SAFETY: `count` < `capacity`, so the offset stays inside the caller's buffer.
            let slot = unsafe { out_indices.add(count) };
            // SAFETY: `slot` is writable per the contract.
            unsafe { slot.write(index as u32) };
        }
        count += 1;
    }
    count
}
