//! The studio's C ABI (`mkd_studio_*`): typed codes, a document with every answer, buffers freed, a draft with undo,
//! and bad arguments refused without a crash.
#![cfg(feature = "studio")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::ptr::{null, null_mut};

use meowpuut_ffi::kdl::studio::*;
use meowpuut_ffi::kdl::{mkd_free_buffer, MKDBuffer};
use serde_json::{json, Value};

const SRC: &str = "@meow 8.0 for keyboard.theme\n// keep\npalette light {\n  keys: #D6D0D0 util #CDC7CA\n}\n";

fn empty() -> MKDBuffer {
    // SAFETY: an all-zero buffer is the freed state `mkd_free_buffer` leaves.
    unsafe { std::mem::zeroed() }
}

/// `MKDBuffer`'s C layout (`include/meowpuut.h`): the fields are the library's, the test reads the bytes.
#[repr(C)]
struct RawBuffer {
    data: *const u8,
    len: usize,
    cap: usize,
}

/// The document in a buffer, and the buffer freed.
fn take(mut b: MKDBuffer) -> Value {
    let raw = unsafe { std::ptr::read(std::ptr::addr_of!(b).cast::<RawBuffer>()) };
    // SAFETY: the buffer came from a studio call and is freed once, after reading.
    let doc = serde_json::from_slice(unsafe { std::slice::from_raw_parts(raw.data, raw.len) }).expect("a JSON document");
    assert!(raw.cap >= raw.len);
    unsafe { mkd_free_buffer(&mut b) };
    doc
}

fn request(v: &Value) -> (i32, Value) {
    let bytes = v.to_string().into_bytes();
    let mut out = empty();
    let code = unsafe { mkd_studio_request(bytes.as_ptr(), bytes.len(), &mut out) };
    (code, take(out))
}

fn on(h: *mut MKDStudio, v: &Value) -> (i32, Value) {
    let bytes = v.to_string().into_bytes();
    let mut out = empty();
    let code = unsafe { mkd_studio_session_request(h, bytes.as_ptr(), bytes.len(), &mut out) };
    (code, take(out))
}

#[test]
fn stateless_requests_carry_a_typed_code_and_a_document() {
    let (code, parts) = request(&json!({ "op": "parts", "source": SRC }));
    assert_eq!(code, 0);
    assert!(parts["parts"].as_array().is_some_and(|a| a.iter().any(|p| p["id"] == "role:util")));
    assert_eq!(request(&json!({ "op": "schema" })).0, 0);
    assert_eq!(request(&json!({ "op": "diagnose", "source": SRC })).0, 0);

    let edit = json!({ "type": "role", "scheme": "light", "role": "util", "color": "rgb(1, 2, 3)" });
    let (code, done) = request(&json!({ "op": "apply", "source": SRC, "edits": [edit] }));
    assert_eq!((code, done["ok"].clone()), (0, json!(true)));
    assert_eq!(done["source"], SRC.replace("#CDC7CA", "#010203"));

    // A refused edit: -41, nothing taken, and the document says how to fix it.
    let bad = json!({ "type": "role", "scheme": "light", "role": "util", "color": "rgb(1, 2, 999)" });
    let (code, refused) = request(&json!({ "op": "apply", "source": SRC, "edits": [bad] }));
    assert_eq!((code, refused["ok"].clone()), (-41, json!(false)));
    assert!(refused["error"]["fix"].is_string());

    // Malformed requests and unknown ops: -40 with a message.
    for raw in [&b"not json"[..], br#"{"op":"nope"}"#, br#"{"op":"replay"}"#] {
        let mut out = empty();
        let code = unsafe { mkd_studio_request(raw.as_ptr(), raw.len(), &mut out) };
        assert_eq!(code, -40, "{}", String::from_utf8_lossy(raw));
        assert!(take(out)["error"].is_string());
    }
}

#[test]
fn replay_says_how_an_extension_draws_a_theme() {
    let ask = |mdl1: u8, thm: u16, extra: Value| {
        let mut v = json!({ "op": "replay", "needs": { "mdl1": 3, "thm_format": 1 }, "replayer": { "mdl1": mdl1, "thm_format": thm } });
        v.as_object_mut().expect("object").extend(extra.as_object().expect("object").clone());
        request(&v)
    };
    assert_eq!(ask(3, 1, json!({})).1["playback"], "full");
    assert_eq!(ask(2, 1, json!({})).1["playback"], "static_snapshot");
    assert_eq!(ask(3, 0, json!({})).1["playback"], "builtin_default");
    assert_eq!(ask(3, 1, json!({ "situation": { "secure_field": true } })).1["playback"], "builtin_default");
    let reasons = ask(2, 1, json!({ "situation": { "full_access": false } })).1["reasons"].clone();
    assert_eq!(reasons.as_array().map(Vec::len), Some(2));
}

#[test]
fn a_draft_edits_undoes_and_closes() {
    let mut err = 7;
    let mut diag = empty();
    let h = unsafe { mkd_studio_open(SRC.as_ptr(), SRC.len(), &mut diag, &mut err) };
    assert!(!h.is_null() && err == 0);
    unsafe { mkd_free_buffer(&mut diag) };

    let edit = json!({ "type": "role", "scheme": "light", "role": "util", "color": "rgb(1, 2, 3)" });
    let (code, done) = on(h, &json!({ "op": "apply", "edits": [edit] }));
    assert_eq!((code, done["revision"].clone()), (0, json!(1)));
    let (_, now) = on(h, &json!({ "op": "source" }));
    assert_eq!(now["source"], SRC.replace("#CDC7CA", "#010203"));
    // Stateless ops run on the draft's text, with the import it began from.
    let (_, changed) = on(h, &json!({ "op": "changed" }));
    assert_eq!(changed["changed"].as_array().map(Vec::len), Some(1));
    let (_, undone) = on(h, &json!({ "op": "undo" }));
    assert_eq!((undone["done"].clone(), undone["source"].clone()), (json!(true), json!(SRC)));
    let (_, redone) = on(h, &json!({ "op": "redo" }));
    assert_eq!(redone["done"], true);
    // A broken text is not adopted.
    let (code, set) = on(h, &json!({ "op": "set_source", "text": "@meow 8.0 for keyboard.theme\npalette light {\n  nope\n}\n" }));
    assert_eq!((code, set["accepted"].clone()), (0, json!(false)));
    assert_eq!(on(h, &json!({ "op": "set_source" })).0, -40);
    unsafe { mkd_studio_close(h) };
    unsafe { mkd_studio_close(null_mut()) };
}

#[test]
fn a_draft_that_does_not_check_is_not_opened() {
    let broken = "@meow 8.0 for keyboard.theme\nfn f( {\n";
    let (mut err, mut diag) = (0, empty());
    let h = unsafe { mkd_studio_open(broken.as_ptr(), broken.len(), &mut diag, &mut err) };
    assert!(h.is_null());
    assert_eq!(err, -43);
    assert!(take(diag)["diagnostics"].as_array().is_some_and(|a| !a.is_empty()));
    // Not UTF-8: -40.
    let mut diag = empty();
    let h = unsafe { mkd_studio_open([0xFFu8, 0xFE].as_ptr(), 2, &mut diag, &mut err) };
    assert!((h.is_null(), err) == (true, -40));
    unsafe { mkd_free_buffer(&mut diag) };
}

#[test]
fn bad_arguments_are_refused_not_followed() {
    let mut out = empty();
    unsafe {
        assert_eq!(mkd_studio_request(null(), 4, &mut out), -1);
        assert_eq!(mkd_studio_request(b"{}".as_ptr(), 2, null_mut()), -1);
        assert_eq!(mkd_studio_session_request(null_mut(), b"{}".as_ptr(), 2, &mut out), -1);
        assert!(mkd_studio_open(null(), 3, &mut out, null_mut()).is_null());
    }
}

#[test]
fn parse_theme_rebind_theme_and_canvas_ops_work_over_c_abi() {
    let script = "@meow 8.0 for keyboard.theme\n\
// @studio-fx {\"mode\":\"test\"}\n\n\
params {\n  glow: num = 0.5 in 0.1..1.0\n}\n\n\
palette light {\n  deck: #E2E3E8\n  bar: #F2EAEB ink #3A3334\n  pill: #8C6D70 -> #846165 text #FFFFFF\n  keys: #D6D0D0 util #CDC7CA accent #946D71\n}\n\n\
layout {\n  place slot=0.0: 5% 0row 1u 1row\n}\n\n\
view backdrop {\n  draw.circle(box.w * 0.5, box.h * 0.5, 24, alpha(#FFFFFF, glow))\n}\n";

    let (code, parsed) = request(&json!({ "op": "parse_theme", "source": script, "params": { "glow": 0.7 } }));
    assert_eq!(code, 0);
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["version"], "8.0");
    assert!(parsed["theme_json"].is_string());
    let nodes = parsed["canvas_nodes"].as_array().expect("canvas_nodes");
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0]["kind"], "place");
    assert_eq!(nodes[0]["slot"], "0.0");
    assert_eq!(nodes[1]["kind"], "view_shape");
    assert_eq!(nodes[1]["layer"], "backdrop");
    assert_eq!(nodes[1]["shape"], "circle");

    let ss = nodes[1]["span_start"].as_u64().unwrap();
    let se = nodes[1]["span_end"].as_u64().unwrap();
    let (code, moved) = request(&json!({
        "op": "apply",
        "source": script,
        "edits": [
            { "type": "set_param", "name": "glow", "value": "0.8" },
            { "type": "move_view_node", "span_start": ss, "span_end": se, "nx": 0.25, "ny": 0.75, "scale": 1.25 }
        ]
    }));
    assert_eq!((code, moved["ok"].clone()), (0, json!(true)));
    let moved_src = moved["source"].as_str().unwrap();
    assert!(moved_src.contains("glow: num = 0.8 in 0.1..1.0"));
    assert!(moved_src.contains("draw.circle(box.w * 0.25, box.h * 0.75, 30,"));

    let mut tj: Value = serde_json::from_str(parsed["theme_json"].as_str().unwrap()).unwrap();
    tj["palette"]["light"]["keyChar"] = json!("#F0F2F4");
    let (code, rebound) = request(&json!({
        "op": "rebind_theme",
        "theme_json": tj.to_string(),
        "source": moved_src,
    }));
    assert_eq!((code, rebound["ok"].clone()), (0, json!(true)));
    let rebound_src = rebound["source"].as_str().unwrap();
    assert!(rebound_src.contains("// @studio-fx {\"mode\":\"test\"}"));
    assert!(rebound_src.contains("place slot=0.0: 5% 0row 1u 1row"));
    assert!(rebound_src.contains("draw.circle(box.w * 0.25, box.h * 0.75, 30,"));
    assert!(rebound_src.contains("#F0F2F4"));

    // Empty source upgrades cleanly via `rebind_theme`.
    let (code, upgraded) = request(&json!({
        "op": "rebind_theme",
        "theme_json": tj.to_string(),
        "source": "",
    }));
    assert_eq!((code, upgraded["ok"].clone()), (0, json!(true)));
    assert!(upgraded["source"].as_str().unwrap().starts_with("@meow 8.0 "));
}

/// `layout_unhonoured` through the C entry the apps already call (Android: `NativeEngine.mkdStudioRequest`).
#[test]
fn the_rules_the_keyboards_do_not_draw_come_through_the_c_entry() {
    let src = format!("{SRC}layout {{\n  idle undo: place 0 0 30 30\n}}\n");
    let (code, doc) = request(&json!({ "op": "layout_unhonoured", "source": src }));
    assert_eq!(code, 0, "{doc}");
    assert_eq!(doc, json!({ "ok": true, "rules": [{ "what": "idle", "item": "undo", "scope": null }] }));
}

/// `share_source` through the C entry: the source to share, without the media lines whose files do not travel.
#[test]
fn the_source_to_share_comes_through_the_c_entry_without_its_media() {
    let mark = format!("  spaceMark: img:{} size 24 24 px 48 48\n", "c3".repeat(32));
    let src = format!("{SRC}surface {{\n  material: glass\n{mark}}}\n");
    let (code, doc) = request(&json!({ "op": "share_source", "source": src }));
    assert_eq!(code, 0, "{doc}");
    assert_eq!(doc, json!({ "ok": true, "source": src.replace(&mark, "") }));
}
