//! `mkd_deny_check`, `mkd_safety_choose`, `mkd_crash_begin`, `mkd_crash_confirm` (plan O1, `docs/mew/OPS.md`).
//! Stateless: the host stores the deny file and the ledger bytes, Core decides.

use std::panic::catch_unwind;

use meowpuut_script::drawlist::BudgetCfg;
use meowpuut_kdl::safety::{choose, CrashLedger, DenyList, Inputs, ListFault, Reason, Tier};
use meowpuut_kdl::thm;

use super::{slice_in, ERR_ARG, ERR_INTERNAL};

/// `reason` codes written by `mkd_safety_choose`.
fn reason_code(r: Reason) -> u8 {
    match r {
        Reason::Ok => 0,
        Reason::ThemeUnreadable => 1,
        Reason::ThemeBlocked => 2,
        Reason::CrashLoop => 3,
        Reason::ListRejected(ListFault::Invalid(_)) => 4,
        Reason::ListRejected(ListFault::Denied { .. }) => 5,
    }
}

/// 0 when `text` is a whole, well-formed deny file (`*out_serial`, when non-NULL, gets its `serial`; the host
/// replaces its stored file only by a strictly larger serial); -1 otherwise (the host keeps the previous file).
///
/// # Safety
/// `text` points to `len` readable bytes (NULL with len 0 is fine).
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_deny_check(text: *const u8, len: usize, out_serial: *mut u32) -> i32 {
    catch_unwind(|| {
        // SAFETY: forwarded caller contract.
        let Some(b) = (unsafe { slice_in(text, len) }) else { return ERR_ARG };
        match std::str::from_utf8(b).ok().map(DenyList::parse) {
            Some(Ok(d)) => {
                if !out_serial.is_null() {
                    // SAFETY: writable per the caller contract.
                    unsafe { out_serial.write(d.serial) };
                }
                0
            }
            _ => -1,
        }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// Picks the tier (`*out_tier`: 0 live, 1 still, 2 default; `*out_reason` 0 ok, 1 THM unreadable, 2 blocked,
/// 3 crash loop, 4 list invalid, 5 op class disabled). `deny` may be empty; an unreadable deny file counts as
/// empty (the host already refused it with `mkd_deny_check`). `live` is the `mkd_build_thm` list (empty = the
/// build failed). `unconfirmed` is `mkd_crash_begin`'s `*out_prior` (0 for a live trial). When `*out_tier` is 1, `*out_still` /
/// `*out_still_len` point into the host's THM bytes (light or dark per `dark`).
///
/// # Safety
/// Every pointer is valid for its length (NULL with length 0 is fine); the out pointers are writable.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[no_mangle]
pub unsafe extern "C" fn mkd_safety_choose(
    deny: *const u8,
    deny_len: usize,
    thm_bytes: *const u8,
    thm_len: usize,
    live: *const u8,
    live_len: usize,
    dark: u8,
    unconfirmed: u8,
    out_tier: *mut u8,
    out_reason: *mut u8,
    out_still: *mut *const u8,
    out_still_len: *mut usize,
) -> i32 {
    catch_unwind(|| {
        if out_tier.is_null() || out_reason.is_null() || out_still.is_null() || out_still_len.is_null() {
            return ERR_ARG;
        }
        // SAFETY: forwarded caller contract.
        let (Some(deny), Some(thm_b), Some(live)) =
            (unsafe { slice_in(deny, deny_len) }, unsafe { slice_in(thm_bytes, thm_len) }, unsafe { slice_in(live, live_len) })
        else {
            return ERR_ARG;
        };
        let deny = std::str::from_utf8(deny).ok().and_then(|t| DenyList::parse(t).ok()).unwrap_or_default();
        let still = thm::snapshot(thm_b, dark != 0).ok().flatten();
        let cfg = BudgetCfg::KEYBOARD_THEME;
        let c = choose(&Inputs {
            deny: &deny,
            theme: thm::container_hash(thm_b).ok(),
            live: (!live.is_empty()).then_some(live),
            still,
            unconfirmed,
            max_bytes: cfg.max_bytes,
            max_ops: cfg.max_ops,
        });
        // SAFETY: writable per the caller contract.
        unsafe {
            out_tier.write(match c.tier {
                Tier::Live => 0,
                Tier::Still => 1,
                Tier::Default => 2,
            });
            out_reason.write(reason_code(c.reason));
            match (c.tier, still) {
                (Tier::Still, Some(s)) => {
                    out_still.write(s.as_ptr());
                    out_still_len.write(s.len());
                }
                _ => {
                    out_still.write(std::ptr::null());
                    out_still_len.write(0);
                }
            }
        }
        0
    })
    .unwrap_or(ERR_INTERNAL)
}

/// Size of the largest ledger (`1 + 7 * 34 = 239`); `out_ledger` must hold this many bytes.
const LEDGER_MAX: usize = 1 + CrashLedger::MAX_ENTRIES * 34;

#[allow(unsafe_code)]
unsafe fn ledger_step(
    ledger: *const u8,
    ledger_len: usize,
    thm_bytes: *const u8,
    thm_len: usize,
    out_ledger: *mut u8,
    out_len: *mut usize,
    f: impl FnOnce(&mut CrashLedger, [u8; 32]) -> u8,
) -> Result<u8, i32> {
    if out_ledger.is_null() || out_len.is_null() {
        return Err(ERR_ARG);
    }
    // SAFETY: forwarded caller contract.
    let (Some(l), Some(t)) = (unsafe { slice_in(ledger, ledger_len) }, unsafe { slice_in(thm_bytes, thm_len) }) else {
        return Err(ERR_ARG);
    };
    let hash = thm::container_hash(t).map_err(|e| e.code())?;
    let mut ledger = CrashLedger::from_bytes(l);
    let prior = f(&mut ledger, hash);
    let b = ledger.to_bytes();
    debug_assert!(b.len() <= LEDGER_MAX);
    // SAFETY: the caller guarantees `LEDGER_MAX` writable bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(b.as_ptr(), out_ledger, b.len());
        out_len.write(b.len());
    }
    Ok(prior)
}

/// Records a start of the THM (call before loading it). `*out_prior` = the number of earlier unconfirmed starts to hand to `mkd_safety_choose`; 0 also means a live
/// recovery trial of a degraded theme (`OPS.md` §3.1). The new ledger
/// goes to `out_ledger` (at least 265 bytes) / `*out_len`; the host persists it before loading the theme.
/// A THM whose container is damaged returns `MKD_E_THM_FORMAT` and writes nothing.
///
/// # Safety
/// As `mkd_safety_choose`; `out_ledger` has room for 265 bytes.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_crash_begin(
    ledger: *const u8,
    ledger_len: usize,
    thm_bytes: *const u8,
    thm_len: usize,
    out_ledger: *mut u8,
    out_len: *mut usize,
    out_prior: *mut u8,
) -> i32 {
    catch_unwind(|| {
        if out_prior.is_null() {
            return ERR_ARG;
        }
        // SAFETY: forwarded caller contract.
        match unsafe { ledger_step(ledger, ledger_len, thm_bytes, thm_len, out_ledger, out_len, |l, h| l.begin(h)) } {
            Ok(p) => {
                // SAFETY: checked non-null.
                unsafe { out_prior.write(p) };
                0
            }
            Err(c) => c,
        }
    })
    .unwrap_or(ERR_INTERNAL)
}

/// Marks this start survived (call after a touch was accepted or on a clean dismissal). `tier` is the one drawn
/// (`mkd_safety_choose`'s `out_tier`): live clears the count, still/default only undo this start's increment.
///
/// # Safety
/// As `mkd_crash_begin`.
#[allow(unsafe_code)]
#[no_mangle]
pub unsafe extern "C" fn mkd_crash_confirm(
    ledger: *const u8,
    ledger_len: usize,
    thm_bytes: *const u8,
    thm_len: usize,
    out_ledger: *mut u8,
    out_len: *mut usize,
    tier: u8,
) -> i32 {
    catch_unwind(|| {
        let tier = match tier {
            0 => Tier::Live,
            1 => Tier::Still,
            2 => Tier::Default,
            _ => return ERR_ARG,
        };
        // SAFETY: forwarded caller contract.
        match unsafe {
            ledger_step(ledger, ledger_len, thm_bytes, thm_len, out_ledger, out_len, |l, h| {
                l.confirm(&h, tier);
                0
            })
        } {
            Ok(_) => 0,
            Err(c) => c,
        }
    })
    .unwrap_or(ERR_INTERNAL)
}
