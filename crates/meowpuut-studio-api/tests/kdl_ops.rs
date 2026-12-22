//! The builder-backed ops of the studio JSON surface: arrange, pick, matrix, cost, feel; stateless and on a draft.

use meowpuut_kdl::builtins::BUILTIN_CURRENT;
use meowpuut_studio_api::{dispatch, StudioSession};
use serde_json::{json, Value};

fn ask(op: &str, extra: Value) -> Value {
    let mut req = json!({ "op": op, "source": BUILTIN_CURRENT, "view": [393.0, 260.0] });
    for (k, v) in extra.as_object().expect("object") {
        req[k] = v.clone();
    }
    let a = dispatch(req.to_string().as_bytes());
    assert_eq!(a.code, 0, "{op}: {}", a.body);
    a.body
}

#[test]
fn arrange_gives_every_key_a_frame() {
    let a = ask("arrange", json!({}));
    assert_eq!(a["ok"], true, "{a}");
    let keys = a["keys"].as_array().expect("keys");
    assert_eq!(keys.len(), 32);
    assert_eq!(keys[0]["part"], "key:0.0");
    assert!(keys[0]["w"].as_f64().is_some_and(|w| w > 20.0));
    assert_eq!(keys[0]["hit"].as_array().map(Vec::len), Some(4));
    assert!(a["issues"].as_array().is_some_and(Vec::is_empty), "{}", a["issues"]);
}

#[test]
fn pick_follows_the_view_it_is_given() {
    for w in [360.0, 393.0, 411.0] {
        let a = ask("arrange", json!({ "view": [w, 260.0] }));
        let k = &a["keys"][11];
        let p = ask("pick", json!({ "view": [w, 260.0], "x": k["cx"], "y": k["cy"] }));
        assert_eq!(p["hits"][0]["part_id"], "key:1.1", "view {w}: {p}");
        assert_eq!(p["hits"][0]["role"], "keys");
    }
}

#[test]
fn cost_feel_and_matrix_answer() {
    let c = ask("cost", json!({}));
    assert!(c["lines"].as_array().is_some_and(|l| l.iter().any(|x| x["what"] == "THM bytes" && x["over"] == false)), "{c}");
    assert_eq!(c["over"], json!([]));
    let f = ask("feel", json!({}));
    assert_eq!(f["ok"], true);
    assert_eq!(f["cues"], json!([]));
    assert_eq!(f["hint"]["env_axes"], 0);
    let m = ask("matrix", json!({}));
    assert_eq!(m["ok"], true);
}

#[test]
fn a_broken_draft_is_a_document_not_a_request_error_and_a_missing_view_is() {
    let a = dispatch(json!({ "op": "arrange", "source": "@meow 8.0 for keyboard.theme\nsurfaceee {\n}\n", "view": [393.0, 260.0] }).to_string().as_bytes());
    assert_eq!(a.code, 0);
    assert_eq!(a.body["ok"], false);
    let b = dispatch(json!({ "op": "pick", "source": BUILTIN_CURRENT, "x": 1, "y": 1 }).to_string().as_bytes());
    assert_eq!(b.code, meowpuut_studio_api::E_REQUEST);
}

#[test]
fn a_session_runs_the_ops_on_its_own_text() {
    let mut s = StudioSession::open(BUILTIN_CURRENT.as_bytes()).unwrap_or_else(|a| panic!("{}", a.body));
    let a = s.request(json!({ "op": "arrange", "view": [393.0, 260.0] }).to_string().as_bytes());
    assert_eq!(a.code, 0, "{}", a.body);
    assert_eq!(a.body["ok"], true);
    assert_eq!(a.body["revision"], 0);
}

#[test]
fn the_schema_lists_the_ops() {
    let s = dispatch(b"{\"op\":\"schema\"}").body;
    let ops: Vec<&str> = s["ops"].as_array().expect("ops").iter().filter_map(|o| o["op"].as_str()).collect();
    assert_eq!(ops, ["arrange", "pick", "matrix", "cost", "feel", "parse_theme", "rebind_theme", "shader_speed_max", "layout_unhonoured", "share_source", "received_source", "import_slot"]);
}

#[test]
fn cost_of_a_broken_draft_is_not_zero_and_pick_needs_its_point() {
    let broken = "@meow 8.0 for keyboard.theme\nsurfaceee {\n}\n";
    let c = dispatch(json!({ "op": "cost", "source": broken }).to_string().as_bytes());
    assert_eq!(c.code, 0);
    assert_eq!(c.body["ok"], false, "{}", c.body);
    assert!(c.body.get("lines").is_none());
    for missing in [json!({ "x": 1.0 }), json!({ "y": 1.0 }), json!({})] {
        let mut req = json!({ "op": "pick", "source": BUILTIN_CURRENT, "view": [393.0, 260.0] });
        for (k, v) in missing.as_object().expect("object") {
            req[k] = v.clone();
        }
        assert_eq!(dispatch(req.to_string().as_bytes()).code, meowpuut_studio_api::E_REQUEST, "{missing}");
    }
}

/// `layout_unhonoured`: the rules the keyboards do not draw (LAYOUT.md §14.6), stateless and on a draft.
#[test]
fn layout_unhonoured_lists_the_rules_the_keyboards_do_not_draw() {
    let src = format!("{BUILTIN_CURRENT}\nlayout {{\n  bar: float 94%\n  cat 莫莫: anchor bar end\n  for zhuyin {{\n    bar: arc 600 40\n  }}\n  for page 3 {{\n    idle undo: place 0 0 30 30\n  }}\n}}\n");
    let req = json!({ "op": "layout_unhonoured", "source": src });
    let a = dispatch(req.to_string().as_bytes());
    assert_eq!(a.code, 0, "{}", a.body);
    assert_eq!(
        a.body,
        json!({ "ok": true, "rules": [
            { "what": "cat", "cat": "莫莫", "kind": "anchor", "scope": null },
            { "what": "bar", "kind": "arc", "scope": { "form": "zhuyin" } },
            { "what": "idle", "item": "undo", "scope": { "form": "page", "page": 3 } },
        ] })
    );
    assert_eq!(ask("layout_unhonoured", json!({}))["rules"], json!([]), "a built-in skin has none");

    let Ok(mut s) = StudioSession::open(src.as_bytes()) else { panic!("opens") };
    let on_draft = s.request(json!({ "op": "layout_unhonoured" }).to_string().as_bytes());
    assert_eq!(on_draft.body["rules"].as_array().map(Vec::len), Some(3), "{}", on_draft.body);
}
