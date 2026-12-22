//! The motion poster's C ABI (CANVAS-LIMITS G-11): `mpl_poster_motion_lists` → the app's renders →
//! `mpl_poster_motion_pack`, buffers freed with `mkd_free_buffer`, the fallbacks and the QR gate.
//! The reference raster stands in for the app's GPU replayer here (tests only, L§7 step 13).
#![cfg(all(feature = "script", feature = "kdl"))]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ptr::{null, null_mut};

use meowpuut_ffi::kdl::{mkd_free_buffer, MKDBuffer};
use meowpuut_ffi::poster::{mpl_poster_motion_lists, mpl_poster_motion_pack, MPL_POSTER_E_GATE};
use meowpuut_ffi::script::mpl_free_json;
use meowpuut_ffi::vm::{MPL_VM_E_ARG, MPL_VM_OK};
use meowpuut_kdl::raster::Rasterizer;
use meowpuut_script::drawlist::FrameState;

const MOVING: &str = "@meow 8.0 for keyboard.canvas\ncart { posterLoop: 1 }\nstate {\n  n: num = 0\n}\n\
    on tick {\n  state.n = state.n + 1\n}\n\
    view {\n  draw.clear(kit.deck)\n  draw.circle(40 + state.n * 4, 80, 14, kit.accent)\n}\n";

/// `MKDBuffer`'s C layout (`include/meowpuut.h`): the fields are the library's, the test reads the bytes.
#[repr(C)]
struct RawBuffer {
    data: *const u8,
    len: usize,
    cap: usize,
}

fn empty() -> MKDBuffer {
    // SAFETY: an all-zero buffer is the freed state `mkd_free_buffer` leaves.
    unsafe { std::mem::zeroed() }
}

/// The bytes of a buffer, and the buffer freed.
fn take(mut b: MKDBuffer) -> Vec<u8> {
    let raw = unsafe { std::ptr::read(std::ptr::addr_of!(b).cast::<RawBuffer>()) };
    let bytes = if raw.data.is_null() { Vec::new() } else { unsafe { std::slice::from_raw_parts(raw.data, raw.len) }.to_vec() };
    unsafe { mkd_free_buffer(&mut b) };
    bytes
}

fn lists(src: &str) -> (i32, u32, u32, u32, Vec<u8>) {
    let (mut out, mut n, mut w, mut h) = (empty(), 0u32, 0u32, 0u32);
    let code = unsafe {
        mpl_poster_motion_lists(src.as_ptr(), src.len(), 1, null(), &mut out, &mut n, &mut w, &mut h, null_mut(), null_mut())
    };
    (code, n, w, h, take(out))
}

#[test]
fn lists_render_and_pack_into_an_animated_webp() {
    let (code, n, w, h, buf) = lists(MOVING);
    assert_eq!((code, n, w, h), (MPL_VM_OK, 15, 480, 240));
    let (mut rgba, mut durations, mut at) = (Vec::new(), Vec::new(), 0usize);
    for _ in 0..n {
        let u32_at = |i: usize| u32::from_le_bytes(buf[i..i + 4].try_into().unwrap());
        durations.push(u32_at(at));
        let len = u32_at(at + 4) as usize;
        let mdl = &buf[at + 8..at + 8 + len];
        at += 8 + len;
        let mut r = Rasterizer::new(320.0, 160.0, 1.5, None);
        r.replay(mdl, &FrameState::default()).unwrap();
        rgba.extend(r.into_rgba8());
    }
    assert_eq!(at, buf.len());
    assert_eq!(durations.iter().sum::<u32>(), 1000);

    let (mut webp, mut why) = (empty(), 9u8);
    let code = unsafe { mpl_poster_motion_pack(rgba.as_ptr(), n, w, h, durations.as_ptr(), &mut webp, &mut why, null_mut(), null_mut()) };
    let webp = take(webp);
    assert_eq!((code, why), (MPL_VM_OK, 0));
    assert_eq!((&webp[0..4], &webp[8..16]), (&b"RIFF"[..], &b"WEBPVP8X"[..]));
    assert_eq!(webp.windows(4).filter(|c| c == b"ANMF").count(), 15);
}

#[test]
fn no_poster_loop_a_zero_side_and_a_still_or_qr_sequence() {
    let still = "@meow 8.0 for keyboard.canvas\nview {\n  draw.clear(kit.deck)\n}\n";
    let (code, n, _, _, buf) = lists(still);
    assert_eq!((code, n, buf.len()), (MPL_VM_OK, 0, 0));

    let frame = vec![255u8; 8 * 8 * 4];
    let (mut webp, mut why) = (empty(), 9u8);
    let two = [frame.clone(), frame.clone()].concat();
    let code = unsafe { mpl_poster_motion_pack(two.as_ptr(), 2, 8, 8, [50u32, 50].as_ptr(), &mut webp, &mut why, null_mut(), null_mut()) };
    assert_eq!((code, why, take(webp).len()), (MPL_VM_OK, 3, 0), "nothing moves: keep the static poster");

    let (mut webp, mut why) = (empty(), 9u8);
    let code = unsafe { mpl_poster_motion_pack(two.as_ptr(), 2, 0, 8, [50u32, 50].as_ptr(), &mut webp, &mut why, null_mut(), null_mut()) };
    assert_eq!(code, MPL_VM_E_ARG);
    take(webp);

    // Three QR finder patterns, 7 px modules on white: the gate refuses with diagnostics.
    let side = 64usize;
    let mut qr = vec![255u8; side * side * 4];
    for (ox, oy) in [(4usize, 4usize), (40, 4), (4, 40)] {
        for y in 0..21 {
            for x in 0..21 {
                let (mx, my) = (x / 3, y / 3);
                let ring = mx.min(my).min(6 - mx).min(6 - my);
                if ring != 1 {
                    qr[((oy + y) * side + ox + x) * 4..][..3].fill(0);
                }
            }
        }
    }
    let seq = [vec![255u8; side * side * 4], qr].concat();
    let (mut webp, mut why, mut diag, mut diag_len) = (empty(), 9u8, null_mut::<u8>(), 0usize);
    let code = unsafe {
        mpl_poster_motion_pack(seq.as_ptr(), 2, side as u32, side as u32, [50u32, 50].as_ptr(), &mut webp, &mut why, &mut diag, &mut diag_len)
    };
    assert_eq!(code, MPL_POSTER_E_GATE);
    assert!(take(webp).is_empty());
    let text = unsafe { std::str::from_utf8(std::slice::from_raw_parts(diag, diag_len)) }.unwrap().to_owned();
    assert!(text.contains("E-SAF-004"), "{text}");
    unsafe { mpl_free_json(diag.cast()) };
}
