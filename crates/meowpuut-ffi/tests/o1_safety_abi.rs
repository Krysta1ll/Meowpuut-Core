//! O1 through the C ABI: ledger round trip and the four fault paths end on the right tier.
#![cfg(feature = "kdl")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]
use meowpuut_ffi::kdl::safety::*;

fn thm() -> Vec<u8> {
    std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../skins/builtin/thm/pixel-3.thm")).unwrap()
}

fn mdl(ops: &[&[u8]]) -> Vec<u8> {
    let body: Vec<u8> = ops.concat();
    let mut v = b"MDL1".to_vec();
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&(ops.len() as u16).to_le_bytes());
    v.extend_from_slice(&((16 + body.len()) as u32).to_le_bytes());
    v.extend_from_slice(&3200u16.to_le_bytes());
    v.extend_from_slice(&1600u16.to_le_bytes());
    v.extend_from_slice(&body);
    v
}

fn choose(deny: &str, t: &[u8], live: &[u8], unconfirmed: u8) -> (u8, u8, usize) {
    let (mut tier, mut reason, mut p, mut n) = (9u8, 9u8, std::ptr::null(), 0usize);
    let rc = unsafe {
        mkd_safety_choose(deny.as_ptr(), deny.len(), t.as_ptr(), t.len(), live.as_ptr(), live.len(), 0, unconfirmed, &mut tier, &mut reason, &mut p, &mut n)
    };
    assert_eq!(rc, 0);
    (tier, reason, n)
}

#[test]
fn four_faults_through_the_abi() {
    let t = thm();
    let clear = [1u8, 0, 8, 0, 0x20, 0x20, 0x20, 0xFF];
    let good = mdl(&[&clear]);
    assert_eq!(choose("", &t, &good, 0).0, 0);
    // bad THM: flipped byte -> default
    let mut bad = t.clone();
    *bad.last_mut().unwrap() ^= 0xFF;
    assert_eq!(choose("", &bad, &good, 0), (2, 1, 0));
    // bad op: unknown opcode 0x0F -> real still
    let bad_op = mdl(&[&clear, &[0x0F, 0, 4, 0]]);
    let (tier, reason, n) = choose("", &t, &bad_op, 0);
    assert_eq!((tier, reason), (1, 4));
    assert!(n > 16);
    // remote disable: SHADE under `class shader` -> still
    let shade = [0x0Eu8, 0, 24, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xC8, 0x42, 0, 0, 0x48, 0x42];
    let shaded = mdl(&[&clear, &shade]);
    assert_eq!(choose("", &t, &shaded, 0).0, 0);
    assert_eq!(choose("mew-deny 1\nclass shader\n", &t, &shaded, 0).0, 1);
    assert_eq!(unsafe { mkd_deny_check(b"mew-deny 1\nclass nope\n".as_ptr(), 22, std::ptr::null_mut()) }, -1);
    let (txt, mut serial) = (b"mew-deny 1\nserial 42\nclass path\n", 0u32);
    assert_eq!(unsafe { mkd_deny_check(txt.as_ptr(), txt.len(), &mut serial) }, 0);
    assert_eq!(serial, 42);
    // crash loop via the ledger bytes
    let mut ledger: Vec<u8> = Vec::new();
    let mut tiers = Vec::new();
    for _ in 0..5 {
        let (mut out, mut n, mut prior) = ([0u8; 265], 0usize, 0u8);
        assert_eq!(unsafe { mkd_crash_begin(ledger.as_ptr(), ledger.len(), t.as_ptr(), t.len(), out.as_mut_ptr(), &mut n, &mut prior) }, 0);
        ledger = out[..n].to_vec();
        tiers.push(choose("", &t, &good, prior).0);
    }
    assert_eq!(tiers, [0, 0, 1, 1, 2]);
    let (mut out, mut n) = ([0u8; 265], 0usize);
    assert_eq!(unsafe { mkd_crash_confirm(ledger.as_ptr(), ledger.len(), t.as_ptr(), t.len(), out.as_mut_ptr(), &mut n, 0) }, 0);
    assert_eq!(n, 1);
}
