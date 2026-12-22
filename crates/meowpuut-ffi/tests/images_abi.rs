//! G-09 local images through the C ABI (`LANGUAGE.md` §9.5, `CANVAS.md` §8.11):
//! encoder (metadata never survives, id = pixel hash), slot refs, slot binding with the
//! `image_bytes` budget, the missing-slot placeholder, and the closed FFI surface
//! (no call returns texel data).
#![cfg(all(feature = "script-vm", feature = "kdl"))]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ptr;

use meowpuut_ffi::kdl::mkd_image_refs;
use meowpuut_ffi::*;
use meowpuut_script::drawlist::{OpIter, OP_IMAGE, OP_IMAGE_DEF, OP_RECT};
use meowpuut_script::host::{decode_rgba8_png, encode_rgba8_png, pixel_id, MISSING_IMAGE_PLACEHOLDER_RGBA};

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn chunks(png: &[u8]) -> Vec<([u8; 4], &[u8])> {
    assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut out = Vec::new();
    let mut at = 8;
    while at < png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = png[at + 4..at + 8].try_into().unwrap();
        out.push((kind, &png[at + 8..at + 8 + len]));
        at += 12 + len;
    }
    out
}

/// Inserts `kind` before the first `IDAT` (where a camera writes eXIf / tEXt).
fn inject(png: &[u8], kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let idat = png.windows(4).position(|w| w == b"IDAT").unwrap() - 4;
    let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    chunk.extend_from_slice(&crc32(&chunk[4..]).to_be_bytes());
    [&png[..idat], &chunk[..], &png[idat..]].concat()
}

/// What a host's decoder hands Core: pixels only, metadata dropped.
fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    let img = decode_rgba8_png(png).unwrap();
    (u32::from(img.width_px), u32::from(img.height_px), img.rgba)
}

fn encode(rgba: &[u8], w: u32, h: u32) -> (Vec<u8>, [u8; 32]) {
    let mut need = 0usize;
    let mut sha = [0u8; 32];
    let rc = unsafe { mpl_vm_image_encode(rgba.as_ptr(), w, h, ptr::null_mut(), 0, &mut need, sha.as_mut_ptr()) };
    assert_eq!(rc, MPL_VM_E_BUFFER);
    let mut png = vec![0u8; need];
    let mut len = 0usize;
    let rc = unsafe { mpl_vm_image_encode(rgba.as_ptr(), w, h, png.as_mut_ptr(), png.len(), &mut len, sha.as_mut_ptr()) };
    assert_eq!((rc, len), (MPL_VM_OK, need));
    (png, sha)
}

#[test]
fn encode_strips_exif_gps_and_id_is_the_pixel_hash() {
    let (w, h) = (7u32, 5u32);
    let rgba: Vec<u8> = (0..w * h * 4).map(|i| (i * 37 % 251) as u8).collect();
    let camera = encode_rgba8_png(w as u16, h as u16, &rgba).unwrap().bytes;
    let camera = inject(&camera, b"eXIf", b"MM\0*\0\0\0\x08GPSLatitude 25.0330 N GPSLongitude 121.5654 E");
    let camera = inject(&camera, b"tEXt", b"Comment\0GPS 25.0330,121.5654");
    let camera = inject(&camera, b"tIME", &[7, 234, 12, 4, 10, 0, 0]);

    let (dw, dh, pixels) = decode(&camera);
    let (png, sha) = encode(&pixels, dw, dh);

    let kinds: Vec<[u8; 4]> = chunks(&png).iter().map(|(k, _)| *k).collect();
    assert_eq!(kinds, [*b"IHDR", *b"IDAT", *b"IEND"]);
    for needle in [&b"GPS"[..], b"eXIf", b"tEXt", b"iTXt", b"zTXt", b"tIME", b"MM\0*"] {
        assert!(!png.windows(needle.len()).any(|x| x == needle), "metadata {needle:?} survived");
    }
    assert_eq!(sha, pixel_id(w as u16, h as u16, &rgba), "id is the pixel hash");
    assert_eq!(decode(&png), (w, h, rgba.clone()), "pixels round-trip");
    assert_eq!(encode(&rgba, w, h).1, sha, "deterministic id");

    let mut len = 0usize;
    let mut sha = [0u8; 32];
    for (bw, bh) in [(0, 4), (4, 0), (2049, 1), (1, 2049)] {
        let rc = unsafe { mpl_vm_image_encode(rgba.as_ptr(), bw, bh, ptr::null_mut(), 0, &mut len, sha.as_mut_ptr()) };
        assert_eq!(rc, MPL_VM_E_ARG, "{bw}x{bh}");
    }
}

fn canvas_vm(src: &str) -> *mut MPLVm {
    let mut err = 0;
    let vm = unsafe { mpl_vm_create(src.as_ptr(), src.len(), 1, u32::MAX, 7, ptr::null(), &mut err) };
    assert!(!vm.is_null(), "create failed: {err}");
    vm
}

fn refs(vm: *const MPLVm) -> Vec<MPLVmImageRef> {
    let mut n = 0usize;
    assert_eq!(unsafe { mpl_vm_image_refs(vm, ptr::null_mut(), 0, &mut n) }, if n == 0 { MPL_VM_OK } else { MPL_VM_E_BUFFER });
    let mut out = vec![MPLVmImageRef { kind: 0, reserved: [0; 3], id: [0; 32] }; n];
    assert_eq!(unsafe { mpl_vm_image_refs(vm, out.as_mut_ptr(), n, &mut n) }, MPL_VM_OK);
    out
}

fn render(vm: *mut MPLVm) -> Vec<u8> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut len = 0usize;
    assert_eq!(unsafe { mpl_vm_render_view(vm, 0, buf.as_mut_ptr(), buf.len(), &mut len) }, MPL_VM_OK);
    buf.truncate(len);
    buf
}

const PHOTO: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const OTHER: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn two_image_canvas() -> String {
    format!(
        "@meow 8.0 for keyboard.canvas\n\
         let a = asset.image(\"img:{PHOTO}\")\n\
         let b = asset.image(\"builtin:paw_print\")\n\
         let c = asset.image(\"img:{OTHER}\")\n\
         view {{\n\
           draw.image(a, 4, 8, 64, 32)\n\
           draw.image(b, 80, 8, 32, 32)\n\
           draw.image(c, 120, 8, 32, 32)\n\
         }}\n"
    )
}

#[test]
fn slot_refs_and_binding_budget_and_placeholder() {
    let vm = canvas_vm(&two_image_canvas());
    let r = refs(vm);
    assert_eq!(r.len(), 3);
    assert_eq!((r[0].kind, r[0].id), (0, [0x11; 32]));
    let mut name = [0u8; 32];
    name[..9].copy_from_slice(b"paw_print");
    assert_eq!((r[1].kind, r[1].id), (1, name));
    assert_eq!((r[2].kind, r[2].id), (0, [0x22; 32]));

    // keyboard.canvas image_bytes = 4 MiB: 1024x1024 + 1x1 RGBA8 is 4 bytes over.
    let over = [MPLVmImage { w: 1024, h: 1024 }, MPLVmImage { w: 1, h: 1 }, MPLVmImage { w: 0, h: 0 }];
    assert_eq!(unsafe { mpl_vm_set_images(vm, over.as_ptr(), 3) }, MPL_VM_E_IMAGE_BUDGET);
    for bad in [&over[..2], &[MPLVmImage { w: 0, h: 9 }, MPLVmImage::default(), MPLVmImage::default()][..]] {
        assert_eq!(unsafe { mpl_vm_set_images(vm, bad.as_ptr(), bad.len()) }, MPL_VM_E_ARG);
    }

    // Slot 0 bound, slots 1-2 missing: IMAGE_DEF(64x32) + IMAGE, then two grey RECTs.
    let fit = [MPLVmImage { w: 64, h: 32 }, MPLVmImage::default(), MPLVmImage::default()];
    assert_eq!(unsafe { mpl_vm_set_images(vm, fit.as_ptr(), 3) }, MPL_VM_OK);
    let mdl = render(vm);
    let (_, ops) = OpIter::new_checked(&mdl, 64 * 1024, 384).expect("valid MDL1");
    let ops: Vec<_> = ops.collect();
    let codes: Vec<u8> = ops.iter().map(|o| o.opcode).collect();
    assert_eq!(codes, [OP_IMAGE_DEF, OP_IMAGE, OP_RECT, OP_RECT]);
    assert_eq!(&ops[0].payload[0..6], &[0, 0, 64, 0, 32, 0]);
    assert_eq!(&ops[0].payload[8..40], &[0x11; 32]);
    for op in &ops[2..] {
        assert_eq!(u32::from_le_bytes(op.payload[16..20].try_into().unwrap()), MISSING_IMAGE_PLACEHOLDER_RGBA);
    }

    // The binding survives mpl_vm_set_env; {0,0} everywhere = all placeholders.
    let none = [MPLVmImage::default(); 3];
    assert_eq!(unsafe { mpl_vm_set_images(vm, none.as_ptr(), 3) }, MPL_VM_OK);
    let codes: Vec<u8> = OpIter::new_checked(&render(vm), 64 * 1024, 384).unwrap().1.map(|o| o.opcode).collect();
    assert_eq!(codes, [OP_RECT, OP_RECT, OP_RECT]);
    unsafe { mpl_vm_destroy(vm) };
}

#[test]
fn keyboard_theme_refs() {
    let src = format!(
        "@meow 8.0 for keyboard.theme\n\
         let bg = asset.image(\"img:{PHOTO}\")\n\
         view backdrop {{\n\
           draw.image(bg, 0, 0, box.w, box.h)\n\
         }}\n"
    );
    let mut out = [MPLVmImageRef { kind: 9, reserved: [0; 3], id: [0; 32] }; 1];
    let mut n = 0usize;
    assert_eq!(unsafe { mkd_image_refs(src.as_ptr(), src.len(), out.as_mut_ptr(), 1, &mut n) }, 0);
    assert_eq!((n, out[0].kind, out[0].id), (1, 0, [0x11; 32]));
    assert_eq!(unsafe { mkd_image_refs(src.as_ptr(), src.len(), ptr::null_mut(), 0, &mut n) }, -7);
    let builtin = "classic";
    assert_eq!(unsafe { mkd_image_refs(builtin.as_ptr(), builtin.len(), ptr::null_mut(), 0, &mut n) }, 0);
    assert_eq!(n, 0);
}

/// Extends `g09_images.rs`'s API-surface test to the FFI: the image calls are a
/// closed set and none hands texel data back (only the PNG the host itself
/// supplied the pixels for, plus ids and sizes).
#[test]
fn ffi_image_surface_is_closed() {
    let header = include_str!("../include/meowpuut.h");
    let mut c_fns: Vec<&str> = header
        .lines()
        .filter_map(|l| l.split_once('(').map(|(head, _)| head))
        .filter(|head| !head.trim_start().starts_with("//") && head.contains(' '))
        .filter_map(|head| head.rsplit([' ', '*']).next())
        .filter(|name| name.starts_with("m") && name.to_ascii_lowercase().contains("image"))
        .collect();
    c_fns.sort_unstable();
    assert_eq!(c_fns, ["mkd_build_from_meow_images", "mkd_image_refs", "mpl_vm_image_encode", "mpl_vm_image_refs", "mpl_vm_set_images"]);

    let sources = [include_str!("../src/vm.rs"), include_str!("../src/vm/images.rs"), include_str!("../src/kdl_jni.rs")];
    let mut jni: Vec<&str> = sources
        .iter()
        .flat_map(|s| s.split("NativeEngine_").skip(1))
        .map(|rest| rest.split('(').next().unwrap())
        .filter(|name| name.to_ascii_lowercase().contains("image"))
        .collect();
    jni.sort_unstable();
    assert_eq!(jni, ["mkdBuildFromMeowImages", "mkdImageRefs", "mplVmImageEncode", "mplVmImageRefs", "mplVmSetImages"]);

    for name in c_fns.iter().chain(&jni) {
        let lower = name.to_ascii_lowercase();
        for banned in ["pixel", "rgba", "texel", "read", "decode", "sample"] {
            assert!(!lower.contains(banned), "image call `{name}` reads pixels back");
        }
    }
}
