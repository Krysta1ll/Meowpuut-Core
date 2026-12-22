//! O1 fault injection: bad THM, bad op, crash loop and remote disable each end on the right tier.

use meowpuut_kdl::safety::{
    check_list, choose, ClassMask, CrashLedger, DenyList, Inputs, ListFault, OpClass, Reason, Tier,
};
use meowpuut_kdl::thm;
use meowpuut_script::drawlist::validate::ValidateError;

const MAX_BYTES: usize = 1 << 20;
const MAX_OPS: u16 = 4096;

fn list(version: u16, ops: &[Vec<u8>]) -> Vec<u8> {
    let body: Vec<u8> = ops.concat();
    let len = 16 + body.len();
    let mut v = Vec::new();
    v.extend_from_slice(b"MDL1");
    v.extend_from_slice(&version.to_le_bytes());
    v.extend_from_slice(&(ops.len() as u16).to_le_bytes());
    v.extend_from_slice(&(len as u32).to_le_bytes());
    v.extend_from_slice(&(400u16 * 8).to_le_bytes());
    v.extend_from_slice(&(200u16 * 8).to_le_bytes());
    v.extend_from_slice(&body);
    v
}

fn op(code: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = vec![code, 0];
    v.extend_from_slice(&((4 + payload.len()) as u16).to_le_bytes());
    v.extend_from_slice(payload);
    v
}

fn clear() -> Vec<u8> {
    op(0x01, &0xFF20_2020u32.to_le_bytes())
}

fn shade() -> Vec<u8> {
    let mut p = vec![0u8; 4];
    for f in [0.0f32, 0.0, 100.0, 50.0] {
        p.extend_from_slice(&f.to_le_bytes());
    }
    op(0x0E, &p)
}

fn builtin_hash() -> [u8; 32] {
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../skins/builtin/thm/pixel-3.thm")).unwrap();
    thm::open(&bytes).unwrap().content_hash()
}

fn inputs<'a>(deny: &'a DenyList, live: Option<&'a [u8]>, still: Option<&'a [u8]>, unconfirmed: u8) -> Inputs<'a> {
    Inputs { deny, theme: Some([7; 32]), live, still, unconfirmed, max_bytes: MAX_BYTES, max_ops: MAX_OPS }
}

#[test]
fn healthy_theme_stays_live() {
    let (live, still) = (list(1, &[clear(), shade()]), list(1, &[clear()]));
    let d = DenyList::default();
    assert_eq!(choose(&inputs(&d, Some(&live), Some(&still), 0)).tier, Tier::Live);
}

#[test]
fn bad_thm_goes_to_default_or_still() {
    let d = DenyList::default();
    let mut bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../skins/builtin/thm/pixel-3.thm")).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xFF;
    assert!(thm::open(&bytes).is_err(), "hash must catch the flipped byte");
    let still = list(1, &[clear()]);
    let mut i = inputs(&d, None, Some(&still), 0);
    i.theme = None;
    assert_eq!(choose(&i), meowpuut_kdl::safety::Choice { tier: Tier::Default, reason: Reason::ThemeUnreadable });
    // Container fine, build failed: the still carries the theme.
    let c = choose(&inputs(&d, None, Some(&still), 0));
    assert_eq!(c.tier, Tier::Still);
}

#[test]
fn bad_op_steps_down_to_still_then_default() {
    let d = DenyList::default();
    let bad = list(1, &[clear(), op(0x0F, &[0; 4])]);
    let still = list(1, &[clear()]);
    let c = choose(&inputs(&d, Some(&bad), Some(&still), 0));
    assert_eq!(c.tier, Tier::Still);
    assert_eq!(c.reason, Reason::ListRejected(ListFault::Invalid(ValidateError::UnknownOpcode { opcode: 0x0F })));
    // The still itself broken: default, never a partial replay.
    let bad_still = list(1, &[op(0x0F, &[0; 4])]);
    assert_eq!(choose(&inputs(&d, Some(&bad), Some(&bad_still), 0)).tier, Tier::Default);
    assert_eq!(choose(&inputs(&d, Some(&bad), None, 0)).tier, Tier::Default);
}

#[test]
fn two_crashes_use_still_four_use_default() {
    let d = DenyList::default();
    let (live, still) = (list(1, &[clear()]), list(1, &[clear()]));
    let mut ledger = CrashLedger::default();
    let h = [7u8; 32];
    let mut tiers = Vec::new();
    for _ in 0..5 {
        // each start dies before confirm; the ledger survives through its bytes
        let n = {
            let mut l = CrashLedger::from_bytes(&ledger.to_bytes());
            let n = l.begin(h);
            ledger = l;
            n
        };
        tiers.push(choose(&inputs(&d, Some(&live), Some(&still), n)).tier);
    }
    assert_eq!(tiers, [Tier::Live, Tier::Live, Tier::Still, Tier::Still, Tier::Default]);
    ledger.confirm(&h, Tier::Live);
    assert_eq!(ledger.begin(h), 0, "a confirmed start clears the count");
}

#[test]
fn ledger_is_bounded_and_survives_garbage() {
    let mut l = CrashLedger::default();
    for i in 0..20u8 {
        l.begin([i; 32]);
    }
    assert_eq!(CrashLedger::from_bytes(&l.to_bytes()), l);
    assert!(l.to_bytes().len() <= 265);
    assert_eq!(CrashLedger::from_bytes(&[200, 1, 2]), CrashLedger::default());
}

#[test]
fn remote_class_disable_and_theme_block() {
    let hex = |h: [u8; 32]| h.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let text = format!("mew-deny 1\nserial 9\n# bad shader pack\nclass shader\ntheme {}\n", hex(builtin_hash()));
    let d = DenyList::parse(&text).unwrap();
    assert_eq!(d.serial, 9);
    assert!(d.classes.contains(OpClass::Shader) && !d.classes.contains(OpClass::Path));
    let (live, still) = (list(1, &[clear(), shade()]), list(1, &[clear()]));
    let c = choose(&inputs(&d, Some(&live), Some(&still), 0));
    assert_eq!(c.tier, Tier::Still);
    assert_eq!(c.reason, Reason::ListRejected(ListFault::Denied { opcode: 0x0E, class: OpClass::Shader }));
    // Blocked theme: default, even though its still is fine.
    let mut i = inputs(&d, Some(&live), Some(&still), 0);
    i.theme = Some(builtin_hash());
    assert_eq!(choose(&i), meowpuut_kdl::safety::Choice { tier: Tier::Default, reason: Reason::ThemeBlocked });
    // The deny mask is applied by the validate hook directly too.
    assert!(check_list(&live, MAX_BYTES, MAX_OPS, 4, ClassMask::NONE).is_ok());
}

#[test]
fn malformed_deny_file_is_rejected_whole() {
    assert!(DenyList::parse("").is_err());
    assert!(DenyList::parse("mew-deny 2\n").is_err());
    assert!(DenyList::parse("mew-deny 1\nclass nonsense\n").is_err());
    assert!(DenyList::parse("mew-deny 1\ntheme abc\n").is_err());
    assert!(DenyList::parse("mew-deny 1\nfoo bar\n").is_err());
}

/// The still is the real `SNAP` section of a built-in THM (`thm::snapshot`, what `mkd_thm_snapshot` returns).
#[test]
fn real_snapshot_is_the_still() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../skins/builtin/thm/pixel-3.thm");
    let bytes = std::fs::read(path).unwrap();
    let hash = thm::open(&bytes).unwrap().content_hash();
    let d = DenyList::default();
    for dark in [false, true] {
        let still = thm::snapshot(&bytes, dark).unwrap().expect("built-ins carry a snapshot");
        let mut i = inputs(&d, None, Some(still), 0);
        i.theme = Some(hash);
        assert_eq!(choose(&i).tier, Tier::Still, "dark={dark}");
        // crash loop with a healthy live list still lands on the real still
        let live = list(1, &[clear()]);
        let mut j = inputs(&d, Some(&live), Some(still), 2);
        j.theme = Some(hash);
        assert_eq!(choose(&j), meowpuut_kdl::safety::Choice { tier: Tier::Still, reason: Reason::CrashLoop });
    }
    // a damaged file yields no snapshot at all: default
    let mut bad = bytes.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xFF;
    assert!(thm::snapshot(&bad, false).is_err());
}

/// Review fix: a theme whose live list always crashes must not climb back to live after a still start is confirmed.
#[test]
fn confirmed_still_keeps_the_live_crash_history() {
    let d = DenyList::default();
    let (live, still) = (list(1, &[clear()]), list(1, &[clear()]));
    let h = [7u8; 32];
    let mut ledger = CrashLedger::default();
    let mut tiers = Vec::new();
    for _ in 0..8 {
        let n = ledger.begin(h);
        let tier = choose(&inputs(&d, Some(&live), Some(&still), n)).tier;
        tiers.push(tier);
        if tier == Tier::Live {
            continue; // crashes before confirm
        }
        ledger.confirm(&h, tier); // the still draws and takes a touch
    }
    // 3 survived still starts earn one live trial (the 6th summon, which crashes again); the retry then waits longer.
    use Tier::{Live as L, Still as S};
    assert_eq!(tiers, [L, L, S, S, S, L, S, S]);
}

/// Review fix: summons that end cleanly without a live crash never accumulate, whatever tier they drew.
#[test]
fn clean_summons_never_accumulate() {
    let h = [9u8; 32];
    let mut ledger = CrashLedger::default();
    for _ in 0..10 {
        assert_eq!(ledger.begin(h), 0);
        ledger.confirm(&h, Tier::Live);
    }
    // a non-crash still start (bad op, n=1) is undone by its own confirm
    ledger.begin(h);
    ledger.confirm(&h, Tier::Still);
    assert_eq!(ledger.begin(h), 0);
}

/// Review fix: two outside kills before the first touch must not degrade a healthy theme for good.
#[test]
fn degraded_theme_recovers_through_a_live_trial() {
    let d = DenyList::default();
    let (live, still) = (list(1, &[clear()]), list(1, &[clear()]));
    let h = [3u8; 32];
    let mut ledger = CrashLedger::default();
    for _ in 0..2 {
        ledger.begin(h); // killed by memory pressure, never confirmed
    }
    let mut tiers = Vec::new();
    for _ in 0..4 {
        let n = ledger.begin(h);
        let tier = choose(&inputs(&d, Some(&live), Some(&still), n)).tier;
        tiers.push(tier);
        ledger.confirm(&h, tier);
    }
    assert_eq!(tiers, [Tier::Still, Tier::Still, Tier::Still, Tier::Live]);
    assert_eq!(ledger.begin(h), 0, "the surviving trial cleared the record");
}

/// A theme that crashes every live trial is retried ever more rarely, never every other summon.
#[test]
fn always_crashing_theme_backs_off() {
    let d = DenyList::default();
    let (live, still) = (list(1, &[clear()]), list(1, &[clear()]));
    let h = [4u8; 32];
    let mut ledger = CrashLedger::default();
    let mut lives = Vec::new();
    for i in 0..40 {
        let n = ledger.begin(h);
        let tier = choose(&inputs(&d, Some(&live), Some(&still), n)).tier;
        if tier == Tier::Live {
            lives.push(i);
        } else {
            ledger.confirm(&h, tier);
        }
    }
    // two crashes, then trials after 3, 6, 12, 12 survived starts
    assert_eq!(lives, [0, 1, 5, 12, 25, 38]);
    // the ledger survives a restart in the middle
    assert_eq!(CrashLedger::from_bytes(&ledger.to_bytes()), ledger);
}

/// Review fix: a still start that survives must undo only its own begin, never an earlier live crash (n=1 case).
#[test]
fn confirmed_still_from_one_crash_keeps_it() {
    let h = [5u8; 32];
    let mut ledger = CrashLedger::default();
    assert_eq!(ledger.begin(h), 0); // live crash, never confirmed
    assert_eq!(ledger.begin(h), 1); // live rejected this time, the still draws
    ledger.confirm(&h, Tier::Still);
    assert_eq!(ledger.begin(h), 1, "the first crash is still on record");
}
