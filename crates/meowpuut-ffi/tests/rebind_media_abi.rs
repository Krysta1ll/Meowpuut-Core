//! `mpl_rebind_theme_meow8_media`: a Studio-picked motion background reaches the program through the C ABI.
//! Run: cargo test -p meowpuut-ffi --features script --test rebind_media_abi
#![cfg(feature = "script")]
#![allow(unsafe_code)]

use std::ffi::CStr;

use meowpuut_ffi::script::{mpl_free_json, mpl_rebind_theme_meow8_media};
use serde_json::{json, Value};

fn rebind(theme: &Value, base: &str, media: &str) -> Value {
    let theme = serde_json::to_vec(theme).unwrap();
    // SAFETY: three live slices for the call; the result is freed below.
    let out = unsafe { mpl_rebind_theme_meow8_media(theme.as_ptr(), theme.len(), base.as_ptr(), base.len(), media.as_ptr(), media.len()) };
    assert!(!out.is_null());
    // SAFETY: a NUL-terminated string Core returned.
    let doc = unsafe { CStr::from_ptr(out) }.to_str().unwrap().to_owned();
    // SAFETY: returned by Core, freed once.
    unsafe { mpl_free_json(out) };
    serde_json::from_str(&doc).unwrap()
}

#[test]
fn the_c_abi_writes_the_motion_background_and_names_what_it_lacks() {
    let mut theme: Value = serde_json::from_str(&meowpuut_skin::ugc_schema::default_theme_json("bg", "bg").unwrap()).unwrap();
    theme["assets"] = json!({ "motionBg": { "file": "bg_motion.webp", "kind": "webp", "scrimOpacity": 0.4 } });
    let hex = "5e".repeat(32);
    let media = json!({ "bg_motion.webp": { "sha256": hex, "px": [320, 180] } }).to_string();

    let made = rebind(&theme, "", &media);
    assert_eq!(made["ok"], true, "{made}");
    let source = made["source"].as_str().unwrap();
    assert!(source.contains(&format!("motionBg: img:{hex} webp scrim 40% px 320 180")), "{source}");
    // Rebound onto that program, once.
    let again = rebind(&theme, source, &media);
    assert_eq!(again["source"].as_str().unwrap().matches("motionBg:").count(), 1, "{again}");

    let lacking = rebind(&theme, source, "{}");
    assert_eq!(lacking, json!({ "ok": false, "media": { "path": "assets.motionBg", "why": "the host gave no hash and size for `bg_motion.webp`" } }));
    let malformed = rebind(&theme, source, "[]");
    assert_eq!((malformed["ok"].clone(), malformed["media"]["path"].clone()), (json!(false), json!("media")), "{malformed}");
    let refused = rebind(&theme, "@meow 8.0 for keyboard.theme\nsurface {", &media);
    assert_eq!(refused, json!({ "ok": false }));
}
