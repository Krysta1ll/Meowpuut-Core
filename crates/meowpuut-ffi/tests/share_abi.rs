//! Share safety ABI: one signed `MPTS1-` code through `mpl_share_verify`,
//! the same work blocked by a signed `blocklist.bin`, and the zh-TW texts.
#![cfg(feature = "script")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ffi::CStr;
use std::ptr;

use meowpuut_ffi::script::mpl_free_json;
use meowpuut_ffi::*;
use meowpuut_skin::blocklist;
use meowpuut_skin::share::{content_hash, encode_code, struct_hash, ShareEnvelopeV1, ShareId, SigningKey};

const GAME: &str = include_str!("../../meowpuut-script/tests/corpus/docs/CANVAS-03.meow");

#[test]
fn verify_then_block_through_the_c_abi() {
    let key = SigningKey::from_bytes(&[5; 32]);
    let mut keys = vec![7u8];
    keys.extend_from_slice(key.verifying_key().as_bytes());
    let forms = meowpuut_script::share::share_forms(GAME).expect("game parses");
    let content = content_hash(&forms.canonical, &[]);
    let structure = struct_hash(forms.structure.as_deref());
    let id = ShareId::parse(b"shr_00000000000000aa").expect("id");
    let env = ShareEnvelopeV1::sign(&key, 7, id, 1_796_000_000, "keyboard.canvas", content, structure).expect("sign");
    let code = encode_code(&env, &forms.canonical);

    let verify = |bin: &[u8], info: &mut MplShareInfo, source: &mut *mut std::ffi::c_char| unsafe {
        mpl_share_verify(code.as_ptr(), code.len(), keys.as_ptr(), keys.len(), bin.as_ptr(), bin.len(), info, source)
    };
    let mut info: MplShareInfo = unsafe { std::mem::zeroed() };
    let mut source = ptr::null_mut();
    assert_eq!(verify(&[], &mut info, &mut source), MPL_OK);
    assert_eq!(unsafe { CStr::from_ptr(source) }.to_str(), Ok(forms.canonical.as_str()));
    unsafe { mpl_free_json(source) };
    assert_eq!(&info.share_id[..20], id.as_bytes());
    assert_eq!((info.has_struct_hash, info.struct_hash), (1, structure.expect("game is non-trivial")));

    // A variant with renamed names and new constants hits the struct hash.
    let bin = blocklist::sign(&key, 7, 1, 1_796_000_100, &[], &[], &[structure.expect("hash")]);
    let mut seq = 0u64;
    let applied = unsafe { mpl_blocklist_apply(ptr::null(), 0, bin.as_ptr(), bin.len(), keys.as_ptr(), keys.len(), &mut seq) };
    assert_eq!((applied, seq), (MPL_OK, 1));
    let mut source = ptr::null_mut();
    assert_eq!(verify(&bin, &mut info, &mut source), MPL_BLOCKED);
    assert!(source.is_null());
    let variant = meowpuut_script::share::share_forms(&GAME.replace("fish", "snack").replace("= 420", "= 9")).expect("variant");
    let variant_struct = struct_hash(variant.structure.as_deref()).expect("hash");
    let check = unsafe { mpl_blocklist_check(bin.as_ptr(), bin.len(), ptr::null(), ptr::null(), variant_struct.as_ptr()) };
    assert_eq!(check, MPL_BLOCKED);

    let mut tampered = code.clone().into_bytes();
    let last = tampered.len() - 3;
    tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
    let bad = unsafe {
        mpl_share_verify(tampered.as_ptr(), tampered.len(), keys.as_ptr(), keys.len(), ptr::null(), 0, ptr::null_mut(), ptr::null_mut())
    };
    assert_eq!(bad, MPL_BAD_SIGNATURE);
    let title = unsafe { CStr::from_ptr(mpl_share_title(bad)) };
    assert_eq!(title.to_str(), Ok("分享碼無效"));
}

const MPL_OK: i32 = 0;
const MPL_BLOCKED: i32 = 3;
const MPL_BAD_SIGNATURE: i32 = 5;
