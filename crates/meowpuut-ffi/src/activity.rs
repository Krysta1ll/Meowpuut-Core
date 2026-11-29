//! C ABI of 時間花在哪裡與好友狀態 (`mp_activity_*`, see the activity block of
//! `include/meowpuut.h`): the time ledger, the tracker the desk-pet process
//! steps, the app table and the Steam Rich Presence builder.
//!
//! One opaque [`MPActivity`] handle per process holds the ledger, the minutes
//! not yet flushed and the tracker. A handle is used on one thread. Strings
//! passed in (app identifiers, display names, song titles, rule identifiers)
//! are NUL-terminated UTF-8 read during the call only; the ledger never keeps
//! them. Every function tolerates NULL (an error code, 0 or a no-op); no input
//! panics into C. All buffers are caller-owned.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};

use meowpuut_activity::ledger::{ActivityState, CodecError, Delta, DAYS, DELTA_BYTES, STATE_BYTES};
use meowpuut_activity::presence::{self, Presence, ShareUntil, Switches, KEYS};
use meowpuut_activity::table::{self, Rule};
use meowpuut_activity::tracker::{Activity, Current, Tracker};
use meowpuut_activity::{Category, Target, CATEGORIES};

use crate::arg_str;
use crate::pets::{bytes, clock, write_out, MPPetsClock};

/// Opaque handle (`MPActivity` in C).
pub struct MPActivity {
    tracker: Tracker,
}

/// Serialized ledger length.
pub const MP_ACTIVITY_STATE_BYTES: usize = STATE_BYTES;
/// Serialized delta length.
pub const MP_ACTIVITY_DELTA_BYTES: usize = DELTA_BYTES;
/// Days the ledger holds.
pub const MP_ACTIVITY_DAYS: usize = DAYS;
/// Number of categories.
pub const MP_ACTIVITY_CATEGORIES: usize = CATEGORIES;
/// Most user rules per call.
pub const MP_ACTIVITY_MAX_RULES: usize = 256;
/// Size of the `app` buffer of `MPActivityCurrent` and of each presence value, with the NUL.
pub const MP_ACTIVITY_TEXT_BYTES: usize = 256;
/// Size of each presence key buffer, with the NUL.
pub const MP_ACTIVITY_KEY_BYTES: usize = 16;

/// Category: 寫作.
pub const MP_ACTIVITY_CAT_WRITE: u32 = 0;
/// 程式.
pub const MP_ACTIVITY_CAT_CODE: u32 = 1;
/// 設計.
pub const MP_ACTIVITY_CAT_DESIGN: u32 = 2;
/// 瀏覽.
pub const MP_ACTIVITY_CAT_WEB: u32 = 3;
/// 通訊.
pub const MP_ACTIVITY_CAT_CHAT: u32 = 4;
/// 影音.
pub const MP_ACTIVITY_CAT_MEDIA: u32 = 5;
/// 遊戲.
pub const MP_ACTIVITY_CAT_GAME: u32 = 6;
/// 學習.
pub const MP_ACTIVITY_CAT_LEARN: u32 = 7;
/// 辦公.
pub const MP_ACTIVITY_CAT_OFFICE: u32 = 8;
/// 其他.
pub const MP_ACTIVITY_CAT_OTHER: u32 = 9;
/// Rule target and `mp_activity_classify` result: not recorded (「不記錄」).
pub const MP_ACTIVITY_HIDDEN: u32 = 254;
/// `category` field when there is none.
pub const MP_ACTIVITY_NO_CATEGORY: u32 = 255;

/// Status: success (also `mp_activity_from_bytes`: the data was read).
pub const MP_ACTIVITY_OK: i32 = 0;
/// `mp_activity_from_bytes`: NULL or empty data, fresh ledger.
pub const MP_ACTIVITY_FRESH: i32 = 1;
/// `mp_activity_from_bytes`: damaged data, fresh ledger.
pub const MP_ACTIVITY_CORRUPT: i32 = 2;
/// `mp_activity_from_bytes`: another format version, fresh ledger.
pub const MP_ACTIVITY_UNKNOWN_VERSION: i32 = 3;
/// NULL handle or NULL required pointer.
pub const MP_ACTIVITY_E_NULL: i32 = -1;
/// `struct_size` or `out_size` below this version's size. Nothing was changed.
pub const MP_ACTIVITY_E_SIZE: i32 = -2;
/// An invalid value, a count over its limit, a NULL array with a count, or text that is not UTF-8. Nothing was changed.
pub const MP_ACTIVITY_E_ARG: i32 = -3;
/// An internal failure was contained; free the handle and load it again.
pub const MP_ACTIVITY_E_PANIC: i32 = -5;

/// `MPActivityInput::flags`: 「記錄時間花在哪裡」 is on (without it nothing counts).
pub const MP_ACTIVITY_RECORDING: u32 = 1;
/// `MPActivityInput::flags` and `MPActivityCurrent::flags`: the foreground is full screen.
pub const MP_ACTIVITY_FULLSCREEN: u32 = 2;
/// `MPActivityInput::flags`: paused by the user.
pub const MP_ACTIVITY_PAUSED: u32 = 4;

/// `state`: recording is off.
pub const MP_ACTIVITY_NOW_OFF: u32 = 0;
/// Paused.
pub const MP_ACTIVITY_NOW_PAUSED: u32 = 1;
/// Away, or no foreground app.
pub const MP_ACTIVITY_NOW_IDLE: u32 = 2;
/// The foreground app is hidden by the user.
pub const MP_ACTIVITY_NOW_HIDDEN: u32 = 3;
/// Active in `category`.
pub const MP_ACTIVITY_NOW_ACTIVE: u32 = 4;

/// `MPActivityShare::flags`: 「讓 Steam 好友看到我在做什麼」.
pub const MP_ACTIVITY_SHARE: u32 = 1;
/// 「顯示 App 名稱」.
pub const MP_ACTIVITY_SHOW_APP: u32 = 2;
/// 「顯示正在聽的歌」.
pub const MP_ACTIVITY_SHOW_TRACK: u32 = 4;
/// `MPActivityShare::until`: until the user turns it off.
pub const MP_ACTIVITY_UNTIL_TURNED_OFF: u32 = 0;
/// Until the monotonic ms in `until_value` (exclusive): "1 hour".
pub const MP_ACTIVITY_UNTIL_MONO: u32 = 1;
/// Through the local day in `until_value`: "today".
pub const MP_ACTIVITY_UNTIL_DAY: u32 = 2;

/// `MPActivityPresence::action`: call `ClearRichPresence()`.
pub const MP_ACTIVITY_PRESENCE_CLEAR: u32 = 0;
/// Call `SetRichPresence(keys[i], values[i])` for each pair; an empty value deletes the key.
pub const MP_ACTIVITY_PRESENCE_SET: u32 = 1;

/// One user override (16 bytes on 64-bit targets).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MPActivityRule {
    /// Bundle id or exe name, NUL-terminated UTF-8 (any case).
    pub id: *const c_char,
    /// `MP_ACTIVITY_CAT_*` or `MP_ACTIVITY_HIDDEN`.
    pub target: u32,
    /// 0.
    pub reserved: u32,
}

/// One step's input (48 bytes on 64-bit targets).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MPActivityInput {
    /// `sizeof(MPActivityInput)` of the caller; at least `MP_ACTIVITY_INPUT_BYTES`.
    pub struct_size: usize,
    /// Now.
    pub clock: MPPetsClock,
    /// The foreground app's bundle id or exe name (a Windows path is accepted),
    /// NUL-terminated UTF-8, read during the call only; NULL or "": no app.
    pub app_id: *const c_char,
    /// Its display name (NULL: none), kept in memory for `mp_activity_current`.
    pub app_name: *const c_char,
    /// Seconds since the last keyboard or pointer input, measured now.
    pub idle_seconds: u32,
    /// `MP_ACTIVITY_RECORDING` | `MP_ACTIVITY_FULLSCREEN` | `MP_ACTIVITY_PAUSED`; unknown bits are ignored.
    pub flags: u32,
}

/// One step's output (16 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MPActivityStepOut {
    /// `MP_ACTIVITY_NOW_*`.
    pub state: u32,
    /// `MP_ACTIVITY_CAT_*` with `MP_ACTIVITY_NOW_ACTIVE`, else `MP_ACTIVITY_NO_CATEGORY`.
    pub category: u32,
    /// Whole minutes this step added to the ledger.
    pub minutes: u32,
    /// Step again after this long (ms) while counting; 0: no timer needed
    /// (step on the next foreground change or input).
    pub wake_after_ms: u32,
}

/// What the status line may show, as the desk-pet process hands it to the
/// companion app (272 bytes, no pointers).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MPActivityCurrent {
    /// `MP_ACTIVITY_NOW_*`.
    pub state: u32,
    /// `MP_ACTIVITY_CAT_*` with `MP_ACTIVITY_NOW_ACTIVE`, else `MP_ACTIVITY_NO_CATEGORY`.
    pub category: u32,
    /// `MP_ACTIVITY_FULLSCREEN`.
    pub flags: u32,
    /// 0.
    pub reserved: u32,
    /// The display name, NUL-terminated UTF-8 ("" when none or not active).
    pub app: [u8; MP_ACTIVITY_TEXT_BYTES],
}

impl Default for MPActivityCurrent {
    fn default() -> Self {
        Self { state: 0, category: MP_ACTIVITY_NO_CATEGORY, flags: 0, reserved: 0, app: [0; MP_ACTIVITY_TEXT_BYTES] }
    }
}

/// The sharing switches (24 bytes on 64-bit targets).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MPActivityShare {
    /// `MP_ACTIVITY_SHARE` | `MP_ACTIVITY_SHOW_APP` | `MP_ACTIVITY_SHOW_TRACK`.
    pub flags: u32,
    /// `MP_ACTIVITY_UNTIL_*`.
    pub until: u32,
    /// Monotonic ms or local day, see `until`.
    pub until_value: u64,
    /// The song now playing, NUL-terminated UTF-8, read during the call only; NULL: none.
    pub track: *const c_char,
}

/// The rich presence to set (1096 bytes, no pointers).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MPActivityPresence {
    /// `MP_ACTIVITY_PRESENCE_CLEAR` or `MP_ACTIVITY_PRESENCE_SET`.
    pub action: u32,
    /// 4 with SET, 0 with CLEAR.
    pub pair_count: u32,
    /// "steam_display", "kind", "app", "track" (NUL-terminated). Never Steam's reserved "status".
    pub keys: [[u8; MP_ACTIVITY_KEY_BYTES]; 4],
    /// NUL-terminated UTF-8; "" deletes the key.
    pub values: [[u8; MP_ACTIVITY_TEXT_BYTES]; 4],
}

impl Default for MPActivityPresence {
    fn default() -> Self {
        Self { action: 0, pair_count: 0, keys: [[0; MP_ACTIVITY_KEY_BYTES]; 4], values: [[0; MP_ACTIVITY_TEXT_BYTES]; 4] }
    }
}

/// One day of the ledger (36 bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MPActivityDay {
    /// Local day index.
    pub day: u32,
    /// Active minutes by `MP_ACTIVITY_CAT_*`.
    pub minutes: [u16; CATEGORIES],
    /// Day parts by category, `1 << part` (0 dawn, 1 day, 2 evening, 3 night, 4 late night).
    pub parts: [u8; CATEGORIES],
    /// 0.
    pub reserved: [u8; 2],
}

/// Size of `MPActivityInput` in this version: 48 on 64-bit targets.
pub const MP_ACTIVITY_INPUT_BYTES: usize = std::mem::size_of::<MPActivityInput>();
/// Size of `MPActivityStepOut`.
pub const MP_ACTIVITY_STEP_OUT_BYTES: usize = 16;
/// Size of `MPActivityCurrent`.
pub const MP_ACTIVITY_CURRENT_BYTES: usize = 272;
/// Size of `MPActivityPresence`.
pub const MP_ACTIVITY_PRESENCE_BYTES: usize = 1096;

const _: () = assert!(std::mem::size_of::<MPActivityStepOut>() == MP_ACTIVITY_STEP_OUT_BYTES);
const _: () = assert!(std::mem::size_of::<MPActivityCurrent>() == MP_ACTIVITY_CURRENT_BYTES);
const _: () = assert!(std::mem::size_of::<MPActivityPresence>() == MP_ACTIVITY_PRESENCE_BYTES);
const _: () = assert!(std::mem::size_of::<MPActivityDay>() == 36);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(MP_ACTIVITY_INPUT_BYTES == 48);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<MPActivityRule>() == 16);
#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<MPActivityShare>() == 24);
const _: () = assert!(STATE_BYTES == 12_824 && DELTA_BYTES == 140 && CATEGORIES == 10);
const _: () = assert!(presence::VALUE_BYTES < MP_ACTIVITY_TEXT_BYTES);
const _: () = assert!(meowpuut_activity::tracker::APP_NAME_BYTES < MP_ACTIVITY_TEXT_BYTES);

const CODES: [&CStr; CATEGORIES] = [c"write", c"code", c"design", c"web", c"chat", c"media", c"game", c"learn", c"office", c"other"];

fn target(value: u32) -> Option<Target> {
    if value == MP_ACTIVITY_HIDDEN {
        return Some(Target::Hidden);
    }
    u8::try_from(value).ok().and_then(Category::from_index).map(Target::Category)
}

fn state_of(activity: Activity) -> (u32, u32) {
    match activity {
        Activity::Off => (MP_ACTIVITY_NOW_OFF, MP_ACTIVITY_NO_CATEGORY),
        Activity::Paused => (MP_ACTIVITY_NOW_PAUSED, MP_ACTIVITY_NO_CATEGORY),
        Activity::Idle => (MP_ACTIVITY_NOW_IDLE, MP_ACTIVITY_NO_CATEGORY),
        Activity::Hidden => (MP_ACTIVITY_NOW_HIDDEN, MP_ACTIVITY_NO_CATEGORY),
        Activity::Active(c) => (MP_ACTIVITY_NOW_ACTIVE, c as u32),
    }
}

fn activity_of(state: u32, category: u32) -> Option<Activity> {
    Some(match state {
        MP_ACTIVITY_NOW_OFF => Activity::Off,
        MP_ACTIVITY_NOW_PAUSED => Activity::Paused,
        MP_ACTIVITY_NOW_IDLE => Activity::Idle,
        MP_ACTIVITY_NOW_HIDDEN => Activity::Hidden,
        MP_ACTIVITY_NOW_ACTIVE => Activity::Active(Category::from_index(u8::try_from(category).ok()?)?),
        _ => return None,
    })
}

/// Copies `s` into a NUL-terminated buffer (it always fits: callers pass at most N − 1 bytes).
fn c_text<const N: usize>(s: &str) -> [u8; N] {
    let mut out = [0u8; N];
    let n = s.len().min(N - 1);
    out[..n].copy_from_slice(&s.as_bytes()[..n]);
    out
}

/// Borrows `count` items; NULL with a zero count is empty, NULL with a count is `None`.
///
/// # Safety
/// `ptr` must be NULL or aligned and valid for reads of `count` items for `'a`.
#[allow(unsafe_code)]
unsafe fn items<'a, T>(ptr: *const T, count: usize) -> Option<&'a [T]> {
    if count == 0 {
        return Some(&[]);
    }
    if ptr.is_null() {
        return None;
    }
    // SAFETY: non-null, aligned and readable for `count` items per the contract.
    Some(unsafe { std::slice::from_raw_parts(ptr, count) })
}

/// A NUL-terminated UTF-8 argument: NULL → `Ok(None)`, not UTF-8 → `Err`.
///
/// # Safety
/// `ptr` must be NULL or point to a NUL-terminated string valid for `'a`.
#[allow(unsafe_code)]
unsafe fn opt_str<'a>(ptr: *const c_char) -> Result<Option<&'a str>, i32> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: non-null and NUL-terminated per the contract.
    unsafe { arg_str(ptr) }.map(Some).ok_or(MP_ACTIVITY_E_ARG)
}

/// Rules from C: every id must be UTF-8 and every target valid.
///
/// # Safety
/// `ptr` NULL or valid for `count` rules, each `id` NULL or NUL-terminated.
#[allow(unsafe_code)]
unsafe fn rules<'a>(ptr: *const MPActivityRule, count: usize) -> Result<Vec<Rule<'a>>, i32> {
    if count > MP_ACTIVITY_MAX_RULES {
        return Err(MP_ACTIVITY_E_ARG);
    }
    // SAFETY: forwarded contract.
    let Some(list) = (unsafe { items(ptr, count) }) else { return Err(MP_ACTIVITY_E_ARG) };
    list.iter()
        .map(|r| {
            // SAFETY: each id NULL or NUL-terminated per the contract.
            let id = unsafe { opt_str(r.id) }?.ok_or(MP_ACTIVITY_E_ARG)?;
            let target = target(r.target).ok_or(MP_ACTIVITY_E_ARG)?;
            Ok(Rule { id, target })
        })
        .collect()
}

/// Creates a handle from the stored ledger. Always returns a handle: NULL,
/// empty, damaged or unknown-version data give a fresh ledger, and `*status`
/// (when not NULL) says `MP_ACTIVITY_OK`, `_FRESH`, `_CORRUPT` or
/// `_UNKNOWN_VERSION`. Recording starts off.
///
/// # Safety
/// `data` NULL or readable for `size` bytes; `status` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_from_bytes(data: *const u8, size: usize, status: *mut i32) -> *mut MPActivity {
    // SAFETY: forwarded contract.
    let input = unsafe { bytes(data, size) };
    let (state, code) = if input.is_empty() {
        (ActivityState::default(), MP_ACTIVITY_FRESH)
    } else {
        match catch_unwind(|| ActivityState::from_bytes(input)) {
            Ok(Ok(state)) => (state, MP_ACTIVITY_OK),
            Ok(Err(CodecError::Version(_))) => (ActivityState::default(), MP_ACTIVITY_UNKNOWN_VERSION),
            _ => (ActivityState::default(), MP_ACTIVITY_CORRUPT),
        }
    };
    if !status.is_null() {
        // SAFETY: non-null and writable per the contract.
        unsafe { status.write(code) };
    }
    Box::into_raw(Box::new(MPActivity { tracker: Tracker::new(state) }))
}

/// Frees a handle.
///
/// # Safety
/// `activity` NULL or a live handle, freed at most once.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_free(activity: *mut MPActivity) {
    if !activity.is_null() {
        // SAFETY: a live Box allocation from `mp_activity_from_bytes`, freed once.
        drop(unsafe { Box::from_raw(activity) });
    }
}

/// Writes the ledger (`MP_ACTIVITY_STATE_BYTES`) when `capacity` is enough;
/// returns `MP_ACTIVITY_STATE_BYTES` (0 for NULL).
///
/// # Safety
/// `activity` NULL or live; `out` NULL or writable for `capacity` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_to_bytes(activity: *const MPActivity, out: *mut u8, capacity: usize) -> usize {
    // SAFETY: NULL or live per the contract.
    let Some(a) = (unsafe { activity.as_ref() }) else { return 0 };
    let encoded = a.tracker.state().to_bytes();
    // SAFETY: forwarded contract.
    unsafe { write_out(&encoded, out, capacity) };
    STATE_BYTES
}

/// Moves the minutes added since the last call into `out`
/// (`MP_ACTIVITY_DELTA_BYTES`), only when `capacity` is enough. Returns
/// `MP_ACTIVITY_DELTA_BYTES` (0 for NULL).
///
/// # Safety
/// `activity` NULL or live and not aliased; `out` NULL or writable for `capacity` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_take_delta(activity: *mut MPActivity, out: *mut u8, capacity: usize) -> usize {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(a) = (unsafe { activity.as_mut() }) else { return 0 };
    if !out.is_null() && capacity >= DELTA_BYTES {
        let encoded = a.tracker.take_delta().to_bytes();
        // SAFETY: forwarded contract; capacity checked above.
        unsafe { write_out(&encoded, out, capacity) };
    }
    DELTA_BYTES
}

/// Adds a delta (`mp_activity_take_delta` of usually another handle).
/// Returns 1, or 0 when the bytes are not a valid delta.
///
/// # Safety
/// `activity` NULL or live and not aliased; `data` NULL or readable for `size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_apply_delta(activity: *mut MPActivity, data: *const u8, size: usize) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(a) = (unsafe { activity.as_mut() }) else { return 0 };
    // SAFETY: forwarded contract.
    let Ok(delta) = Delta::from_bytes(unsafe { bytes(data, size) }) else { return 0 };
    i32::from(catch_unwind(AssertUnwindSafe(|| a.tracker.apply_delta(&delta))).is_ok())
}

/// Joins a stored ledger (`mp_activity_to_bytes` of another handle or the
/// file). Returns 1, or 0 when the bytes are not a valid ledger.
///
/// # Safety
/// `activity` NULL or live and not aliased; `data` NULL or readable for `size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_merge(activity: *mut MPActivity, data: *const u8, size: usize) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(a) = (unsafe { activity.as_mut() }) else { return 0 };
    // SAFETY: forwarded contract.
    let Ok(other) = ActivityState::from_bytes(unsafe { bytes(data, size) }) else { return 0 };
    i32::from(catch_unwind(AssertUnwindSafe(|| a.tracker.merge(&other))).is_ok())
}

/// Clears every day and raises the epoch (「清除貓咪紀錄」); the keep setting
/// stays. Flush afterwards; do not just delete the file.
///
/// # Safety
/// `activity` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_clear(activity: *mut MPActivity) {
    // SAFETY: NULL or a unique live handle per the contract.
    if let Some(a) = unsafe { activity.as_mut() } {
        a.tracker.clear();
    }
}

/// "Keep the last `days` days": 0 = all 400, otherwise 1–400 (the app offers
/// 90); days before `today − days + 1` are deleted for good. Returns
/// `MP_ACTIVITY_OK`, `_E_NULL` or `_E_ARG` (over 400; nothing changed).
///
/// # Safety
/// `activity` NULL or live and not aliased.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_set_keep_days(activity: *mut MPActivity, days: u32, today: u32) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(a) = (unsafe { activity.as_mut() }) else { return MP_ACTIVITY_E_NULL };
    let Ok(days) = u16::try_from(days) else { return MP_ACTIVITY_E_ARG };
    if a.tracker.set_keep_days(days, today) {
        MP_ACTIVITY_OK
    } else {
        MP_ACTIVITY_E_ARG
    }
}

/// The keep setting (0 = all); 0 for NULL.
///
/// # Safety
/// `activity` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_keep_days(activity: *const MPActivity) -> u32 {
    // SAFETY: NULL or live per the contract.
    unsafe { activity.as_ref() }.map_or(0, |a| u32::from(a.tracker.state().keep().days))
}

/// Copies up to `capacity` days, oldest first; returns how many there are
/// (call with `capacity` 0 to size the buffer; at most `MP_ACTIVITY_DAYS`).
///
/// # Safety
/// `activity` NULL or live; `out` NULL or writable for `capacity` days.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_days(activity: *const MPActivity, out: *mut MPActivityDay, capacity: usize) -> usize {
    // SAFETY: NULL or live per the contract.
    let Some(a) = (unsafe { activity.as_ref() }) else { return 0 };
    let mut count = 0;
    for (i, d) in a.tracker.state().days().enumerate() {
        if !out.is_null() && i < capacity {
            let day = MPActivityDay { day: d.day, minutes: d.minutes, parts: d.parts, reserved: [0; 2] };
            // SAFETY: `i` < `capacity`, so the offset stays inside the caller's buffer.
            let slot = unsafe { out.add(i) };
            // SAFETY: `slot` is writable per the contract.
            unsafe { slot.write(day) };
        }
        count = i + 1;
    }
    count
}

/// Replaces the user's overrides (copied; applied from the next step).
/// Returns `MP_ACTIVITY_OK`, `_E_NULL`, or `_E_ARG` (more than
/// `MP_ACTIVITY_MAX_RULES`, NULL array with a count, a NULL or non-UTF-8 id,
/// an invalid target; nothing changed).
///
/// # Safety
/// `activity` NULL or live and not aliased; `rules` NULL or valid for `count`
/// rules whose ids are NUL-terminated.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_set_rules(activity: *mut MPActivity, rule_list: *const MPActivityRule, count: usize) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(a) = (unsafe { activity.as_mut() }) else { return MP_ACTIVITY_E_NULL };
    // SAFETY: forwarded contract.
    match unsafe { rules(rule_list, count) } {
        Ok(list) => match catch_unwind(AssertUnwindSafe(|| a.tracker.set_rules(&list))) {
            Ok(()) => MP_ACTIVITY_OK,
            Err(_) => MP_ACTIVITY_E_PANIC,
        },
        Err(code) => code,
    }
}

/// Where an identifier's time goes with these rules: `MP_ACTIVITY_CAT_*`
/// (unknown → `MP_ACTIVITY_CAT_OTHER`, also for NULL) or `MP_ACTIVITY_HIDDEN`;
/// `MP_ACTIVITY_E_ARG` for invalid rules or a non-UTF-8 id.
///
/// # Safety
/// `id` NULL or NUL-terminated; `rules` as for `mp_activity_set_rules`.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_classify(id: *const c_char, rule_list: *const MPActivityRule, count: usize) -> i32 {
    // SAFETY: forwarded contract.
    let Ok(id) = (unsafe { opt_str(id) }) else { return MP_ACTIVITY_E_ARG };
    // SAFETY: forwarded contract.
    let list = match unsafe { rules(rule_list, count) } {
        Ok(list) => list,
        Err(code) => return code,
    };
    match catch_unwind(|| table::classify(id.unwrap_or(""), &list)) {
        Ok(Target::Category(c)) => c as i32,
        Ok(Target::Hidden) => MP_ACTIVITY_HIDDEN as i32,
        Err(_) => MP_ACTIVITY_E_PANIC,
    }
}

/// The category's stable ASCII code ("write" … "other"), static; NULL when out of range.
#[no_mangle]
#[allow(unsafe_code)]
pub extern "C" fn mp_activity_category_code(category: u32) -> *const c_char {
    CODES.get(category as usize).map_or(std::ptr::null(), |c| c.as_ptr())
}

/// One step of the tracker: reports the foreground app, idle seconds and
/// switches, then credits the time since the previous step (under what held
/// during it) and fills `*out`. Step on every foreground change and again
/// after `wake_after_ms`. Returns `MP_ACTIVITY_OK`, `_E_NULL`, `_E_SIZE`,
/// `_E_ARG` (text that is not UTF-8) or `_E_PANIC`; `*out` is written only on OK.
///
/// # Safety
/// `activity` NULL or live and not aliased; `input` NULL or valid with its
/// strings NULL or NUL-terminated; `out` writable for `out_size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_step(
    activity: *mut MPActivity,
    input: *const MPActivityInput,
    out: *mut MPActivityStepOut,
    out_size: usize,
) -> i32 {
    // SAFETY: NULL or a unique live handle per the contract.
    let Some(a) = (unsafe { activity.as_mut() }) else { return MP_ACTIVITY_E_NULL };
    // SAFETY: NULL or valid per the contract.
    let Some(i) = (unsafe { input.as_ref() }) else { return MP_ACTIVITY_E_NULL };
    if out.is_null() {
        return MP_ACTIVITY_E_NULL;
    }
    if out_size < MP_ACTIVITY_STEP_OUT_BYTES || i.struct_size < MP_ACTIVITY_INPUT_BYTES {
        return MP_ACTIVITY_E_SIZE;
    }
    // SAFETY: NULL or NUL-terminated per the contract.
    let (Ok(id), Ok(name)) = (unsafe { opt_str(i.app_id) }, unsafe { opt_str(i.app_name) }) else {
        return MP_ACTIVITY_E_ARG;
    };
    let c = clock(&i.clock);
    let flags = i.flags;
    let run = catch_unwind(AssertUnwindSafe(|| {
        let t = &mut a.tracker;
        t.set_recording(flags & MP_ACTIVITY_RECORDING != 0);
        t.paused(flags & MP_ACTIVITY_PAUSED != 0);
        t.fullscreen(flags & MP_ACTIVITY_FULLSCREEN != 0);
        t.foreground(id.unwrap_or(""), name);
        t.idle_seconds(i.idle_seconds);
        let minutes = t.tick(c);
        (minutes, t.current().activity, t.wake_after_ms())
    }));
    let Ok((minutes, now, wake)) = run else { return MP_ACTIVITY_E_PANIC };
    let (state, category) = state_of(now);
    let o = MPActivityStepOut { state, category, minutes, wake_after_ms: wake.unwrap_or(0) };
    // SAFETY: `out` is non-null and writable for at least MP_ACTIVITY_STEP_OUT_BYTES bytes.
    unsafe { out.write(o) };
    MP_ACTIVITY_OK
}

/// What the status line may show now, for the desk-pet process to hand to the
/// companion app. Returns `MP_ACTIVITY_OK`, `_E_NULL` or `_E_SIZE`.
///
/// # Safety
/// `activity` NULL or live; `out` NULL or writable for `out_size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_current(activity: *const MPActivity, out: *mut MPActivityCurrent, out_size: usize) -> i32 {
    // SAFETY: NULL or live per the contract.
    let Some(a) = (unsafe { activity.as_ref() }) else { return MP_ACTIVITY_E_NULL };
    if out.is_null() {
        return MP_ACTIVITY_E_NULL;
    }
    if out_size < MP_ACTIVITY_CURRENT_BYTES {
        return MP_ACTIVITY_E_SIZE;
    }
    let Ok(now) = catch_unwind(AssertUnwindSafe(|| a.tracker.current())) else { return MP_ACTIVITY_E_PANIC };
    let (state, category) = state_of(now.activity);
    let o = MPActivityCurrent {
        state,
        category,
        flags: if now.fullscreen { MP_ACTIVITY_FULLSCREEN } else { 0 },
        reserved: 0,
        app: c_text(now.app.as_deref().unwrap_or("")),
    };
    // SAFETY: `out` is non-null and writable for at least MP_ACTIVITY_CURRENT_BYTES bytes.
    unsafe { out.write(o) };
    MP_ACTIVITY_OK
}

/// Builds the Steam rich presence from `current` (as `mp_activity_current`
/// wrote it, possibly in another process), the switches and the clock.
/// Returns `MP_ACTIVITY_OK`, `_E_NULL`, `_E_SIZE`, or `_E_ARG` (an unknown
/// state, category or `until`, an `app` without NUL, text that is not UTF-8);
/// `*out` is written only on OK.
///
/// # Safety
/// Pointers NULL or valid; `share->track` NULL or NUL-terminated; `out`
/// writable for `out_size` bytes.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_activity_presence(
    current: *const MPActivityCurrent,
    share: *const MPActivityShare,
    clock_in: *const MPPetsClock,
    out: *mut MPActivityPresence,
    out_size: usize,
) -> i32 {
    // SAFETY: NULL or valid per the contract.
    let (Some(cur), Some(sh), Some(c)) = (unsafe { current.as_ref() }, unsafe { share.as_ref() }, unsafe { clock_in.as_ref() }) else {
        return MP_ACTIVITY_E_NULL;
    };
    if out.is_null() {
        return MP_ACTIVITY_E_NULL;
    }
    if out_size < MP_ACTIVITY_PRESENCE_BYTES {
        return MP_ACTIVITY_E_SIZE;
    }
    let Some(activity) = activity_of(cur.state, cur.category) else { return MP_ACTIVITY_E_ARG };
    let Ok(app) = CStr::from_bytes_until_nul(&cur.app).map(CStr::to_str) else { return MP_ACTIVITY_E_ARG };
    let Ok(app) = app else { return MP_ACTIVITY_E_ARG };
    let until = match sh.until {
        MP_ACTIVITY_UNTIL_TURNED_OFF => ShareUntil::TurnedOff,
        MP_ACTIVITY_UNTIL_MONO => ShareUntil::Mono(sh.until_value),
        MP_ACTIVITY_UNTIL_DAY => ShareUntil::Day(u32::try_from(sh.until_value).unwrap_or(u32::MAX)),
        _ => return MP_ACTIVITY_E_ARG,
    };
    // SAFETY: NULL or NUL-terminated per the contract.
    let Ok(track) = (unsafe { opt_str(sh.track) }) else { return MP_ACTIVITY_E_ARG };
    let now = Current {
        activity,
        app: (!app.is_empty()).then(|| app.to_owned()),
        fullscreen: cur.flags & MP_ACTIVITY_FULLSCREEN != 0,
    };
    let switches = Switches {
        share: sh.flags & MP_ACTIVITY_SHARE != 0,
        show_app: sh.flags & MP_ACTIVITY_SHOW_APP != 0,
        show_track: sh.flags & MP_ACTIVITY_SHOW_TRACK != 0,
    };
    let c = clock(c);
    let Ok(built) = catch_unwind(|| presence::build(&now, switches, track, until, c)) else { return MP_ACTIVITY_E_PANIC };
    let mut o = MPActivityPresence::default();
    if let Presence::Set(rich) = built {
        o.action = MP_ACTIVITY_PRESENCE_SET;
        o.pair_count = 4;
        for (n, (key, value)) in rich.pairs().into_iter().enumerate() {
            debug_assert_eq!(key, KEYS[n]);
            o.keys[n] = c_text(key);
            o.values[n] = c_text(value);
        }
    }
    // SAFETY: `out` is non-null and writable for at least MP_ACTIVITY_PRESENCE_BYTES bytes.
    unsafe { out.write(o) };
    MP_ACTIVITY_OK
}
