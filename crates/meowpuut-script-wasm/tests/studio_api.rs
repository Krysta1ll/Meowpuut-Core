use meowpuut_script_wasm::studio_api::studio;
use serde_json::json;

const SRC: &str = "@meow 8.0 for keyboard.theme\n// keep\npalette light {\n  keys: #D6D0D0 util #CDC7CA\n}\n";

#[test]
fn apply_returns_source_and_an_inverse_that_restores_it() {
    let req = json!({ "op": "apply", "source": SRC, "edits": [{ "type": "role", "scheme": "light", "role": "util", "color": "rgb(1, 2, 3)" }] });
    let out = studio(req.to_string().as_bytes());
    assert_eq!(out["ok"], true, "{out}");
    let new = out["source"].as_str().expect("source");
    assert_eq!(new, SRC.replace("#CDC7CA", "#010203"));
    assert!(new.contains("// keep"));
    let inv = &out["inverse"][0];
    assert_eq!(inv["text"], "#CDC7CA");
}

#[test]
fn bad_colour_is_an_error_with_a_fix_and_unknown_ops_fail_cleanly() {
    let req = json!({ "op": "apply", "source": SRC, "edits": [{ "type": "role", "scheme": "light", "role": "util", "color": "rgb(1, 2, 999)" }] });
    let out = studio(req.to_string().as_bytes());
    assert_eq!(out["ok"], false);
    assert!(out["error"]["fix"].as_str().is_some_and(|f| f.contains("rgb(r, g, b)")));
    assert!(studio(b"{\"op\":\"nope\"}")["error"].is_string());
    assert!(studio(b"not json")["error"].is_string());
}

#[test]
fn parts_and_schema_answer() {
    let parts = studio(json!({ "op": "parts", "source": SRC }).to_string().as_bytes());
    assert!(parts["parts"].as_array().is_some_and(|a| a.iter().any(|p| p["id"] == "role:util")));
    let schema = studio(b"{\"op\":\"schema\"}");
    assert!(schema["caps"].as_array().is_some_and(|a| a.len() > 20));
}
