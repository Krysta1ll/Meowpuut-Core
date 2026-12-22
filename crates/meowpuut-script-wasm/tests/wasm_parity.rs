//! STUDIO_V2 §6 / HOSTS.md H16: `mew.wasm` answers every studio request
//! with the same bytes as the native build of this crate: the `MDL1` of every
//! goldens-ios input and of every host example, and the same JSON documents
//! (diagnostic codes, zh-Hant titles, spans). `tests/wasm_parity.mjs` runs
//! the cases on the wasm module (and refuses a module that imports anything:
//! the G-20 Worker negative test).
//!
//! ```sh
//! MEW_WASM=…/mew.wasm MEW_IOS_MANIFEST=…/parity/ios/manifest.json \
//!   [MEW_GOLDENS=Tests/kdl-goldens] cargo test -p meowpuut-script-wasm --test wasm_parity -- --ignored
//! ```

use meowpuut_script::host::table::simulate;
use meowpuut_script::host::{Cap, Exec, HostId};
use meowpuut_script::studio::{Component, NEUTRAL_THEME};
use meowpuut_script::{check::save::sha256, mpl_prompt};
use meowpuut_script_wasm::{kdl, studio, vm};
use serde_json::{json, Value};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SKINS: [&str; 5] = ["current", "classic", "pixel", "centenary", "glyph"];
const IOS_CANDIDATES: [&str; 4] = ["喵撲", "你好", "小貓", "今天"];
const SAVE_KEY: [u8; 32] = [7; 32];

/// One request; `kind` picks the export (see `wasm_parity.mjs`).
fn case(name: String, kind: &str, fields: Value) -> Value {
    let mut c = json!({ "name": name, "kind": kind });
    c.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
    c
}

fn kdl_case(name: String, request: Value) -> Value {
    case(name, "kdl", json!({ "request": request.to_string() }))
}

/// The inputs of the iOS skin goldens (`meowpuut-kdl/examples/kdl_goldens.rs`).
fn golden_cases(manifest: &Value) -> Vec<Value> {
    let caps = manifest["captures"].as_array().expect("manifest captures");
    let find = |theme: &str, state: &str, app: &str| {
        caps.iter().find(|c| c["theme"] == theme && c["state"] == state && c["appearance"] == app).cloned().unwrap_or_else(|| panic!("no {theme} {state}-{app} capture"))
    };
    let mut out = Vec::new();
    for id in SKINS {
        for app in ["light", "dark"] {
            let cap = find(id, "idle", app);
            let base = json!({ "theme": { "builtin": id }, "layout": { "capture": cap }, "appearance": app, "bar": "idle" });
            out.push(kdl_case(format!("skin_{id}_idle-{app}"), base.clone()));
            if app == "dark" {
                continue;
            }
            let a = cap["keys"].as_array().unwrap().iter().position(|k| k["label"] == "a").expect("key a");
            let mut press = base.clone();
            press["popup_key"] = json!(a);
            out.push(kdl_case(format!("skin_{id}_press_a_t0-{app}"), press));
            let cand = json!({ "theme": { "builtin": id }, "layout": { "capture": find(id, "candidates", app) }, "appearance": app, "bar": { "candidates": IOS_CANDIDATES } });
            out.push(kdl_case(format!("skin_{id}_candidates-{app}"), cand));
        }
    }
    out
}

/// The snapshot a row lets the panel feed, at one moment.
fn panel(host: HostId, minute: u8) -> Value {
    let p = simulate(host).panel;
    let mut env = json!({});
    if p.contains(Cap::Clock) {
        env["clock"] = json!({ "hour": 21, "minute": minute });
    }
    if p.contains(Cap::Date) {
        env["date"] = json!({ "year": 2026, "month": 12, "day": 4, "weekday": 5, "day_of_year": 338 });
    }
    if p.contains(Cap::Battery) {
        env["battery"] = json!({ "level": 0.35, "charging": true });
    }
    if p.contains(Cap::Session) {
        env["session"] = json!({ "state": "focus", "kind": "focus", "step": 2, "steps": 4, "started_at": 0, "ends_at": 1500, "minutes": 25 });
    }
    env
}

/// One example per host: theme through the KDL builder, live hosts stepped
/// in the VM, baked hosts per view and snapshot, `kit` verified.
fn host_cases() -> Vec<Value> {
    let mut out = Vec::new();
    for host in HostId::ALL {
        let src = mpl_prompt::example(host);
        let name = format!("host_{}", host.id());
        match host.profile().exec {
            Exec::BakeTheme => {
                let req = json!({ "theme": { "source": src }, "layout": { "profile": "iphone-17-pro-max", "state": "idle" }, "appearance": "light", "bar": "idle" });
                out.push(kdl_case(format!("{name}_kdl"), req));
                out.push(case(name, "verify", json!({ "source": src, "host": host.id() })));
            }
            Exec::DataOnly | Exec::Outfit | Exec::Pattern => out.push(case(name, "verify", json!({ "source": src, "host": host.id() }))),
            Exec::Live => {
                let caps = host.profile().caps;
                let mut steps = vec![json!({ "env": panel(host, 0), "events": [{ "kind": "start" }] }), json!({ "events": [{ "kind": "tick" }, { "kind": "tick" }] })];
                if caps.contains(Cap::Pads) {
                    steps.push(json!({ "events": [{ "kind": "press", "x": 160, "y": 80 }] }));
                    steps.push(json!({ "events": [{ "kind": "tick" }, { "kind": "release", "x": 160, "y": 80 }] }));
                }
                if caps.contains(Cap::Touch) {
                    steps.push(json!({ "events": [{ "kind": "touch", "id": 0, "phase": "down", "x": 100, "y": 60 }, { "kind": "touch", "id": 0, "phase": "up", "x": 100, "y": 60 }] }));
                }
                steps.extend((0..20).map(|i| json!({ "env": panel(host, i), "events": [{ "kind": "tick" }] })));
                let steps: Vec<String> = steps.iter().map(Value::to_string).collect();
                let saves = meowpuut_script::check(src, None).checked.is_some_and(|c| c.caps.contains(Cap::Save));
                out.push(case(name, "vm", json!({ "source": src, "seed": 7, "steps": steps, "save": saves })));
            }
            Exec::BakeViews => {
                let views = load_views(src);
                let steps: Vec<String> = views
                    .iter()
                    .flat_map(|v| [0, 45].map(|m| json!({ "env": panel(host, m), "view": v }).to_string()))
                    .collect();
                out.push(case(name, "vm", json!({ "source": src, "seed": 7, "steps": steps, "save": false })));
            }
        }
    }
    out
}

fn load_views(src: &str) -> Vec<Value> {
    let doc = vm::load(src.as_bytes(), 7);
    assert!(doc.ok, "{:?}", doc.error);
    vm::free(doc.handle);
    doc.views.into_iter().map(|v| v.map_or(Value::Null, Value::String)).collect()
}

fn studio_cases() -> Vec<Value> {
    let mut out = vec![kdl_case(
        "neutral_theme_ninekey".into(),
        json!({ "theme": { "source": NEUTRAL_THEME }, "layout": { "profile": "android-pixel-9", "state": "ninekey" }, "appearance": "dark", "bar": "idle" }),
    )];
    for c in Component::ALL {
        out.push(case(format!("component_{}", c.id()), "verify_component", json!({ "source": mpl_prompt::component_example(c), "component": c.id() })));
        out.push(case(format!("card_{}", c.id()), "card", json!({ "component": c.id() })));
    }
    // A foreign line: E-STU-001 with its zh-Hant title and span.
    let foreign = "@meow 8.0 for keyboard.theme\n\nsurface {\n  material: glass 50%\n}\n";
    out.push(case("component_foreign".into(), "verify_component", json!({ "source": foreign, "component": "theme.keys" })));
    let heads = json!({ "kit": mpl_prompt::example(HostId::Kit), "heads": [
        { "component": "theme.keys", "source": mpl_prompt::component_example(Component::ThemeKeys) },
        { "component": "theme.deck", "source": mpl_prompt::component_example(Component::ThemeDeck) },
        { "component": "theme.bar", "source": "@meow 8.0 for keyboard.theme\n\npalette light {\n  bar: ${nope} ink #111111 / #444444\n}\n" },
    ] });
    out.push(case("combine".into(), "combine", json!({ "request": heads.to_string() })));
    out
}

/// `(json, tail)` per call, as the ABI frames them.
type Outputs = Vec<(String, Vec<u8>)>;

fn native(c: &Value) -> Outputs {
    let s = |v: &Value| v.as_str().unwrap().to_string();
    match c["kind"].as_str().unwrap() {
        "kdl" => {
            let (d, mdl) = kdl::build(s(&c["request"]).as_bytes());
            assert!(d.ok, "{}: {:?} {:?}", c["name"], d.error, d.diagnostics);
            vec![(doc(&d), mdl)]
        }
        "verify" => vec![(doc(&studio::verify(&s(&c["source"]), &s(&c["host"]))), Vec::new())],
        "verify_component" => vec![(doc(&studio::verify_component(&s(&c["source"]), &s(&c["component"]))), Vec::new())],
        "card" => vec![(doc(&studio::component_card(&s(&c["component"])).expect("known component")), Vec::new())],
        "combine" => vec![(doc(&studio::combine(s(&c["request"]).as_bytes())), Vec::new())],
        "vm" => {
            let load = vm::load(s(&c["source"]).as_bytes(), c["seed"].as_u64().unwrap());
            assert!(load.ok, "{}: {:?} {:?}", c["name"], load.error, load.diagnostics);
            let handle = load.handle;
            let mut out = vec![(doc(&load), Vec::new())];
            for step in c["steps"].as_array().unwrap() {
                let (d, mdl) = vm::step(handle, s(step).as_bytes());
                assert!(d.ok && !mdl.is_empty(), "{} {step}: {:?} {:?}", c["name"], d.error, d.diagnostics);
                out.push((doc(&d), mdl));
            }
            if c["save"] == true {
                let (d, blob) = vm::save(handle, &SAVE_KEY);
                assert!(d.ok, "{}: {:?}", c["name"], d.error);
                out.push((doc(&d), blob.clone()));
                out.push((doc(&vm::restore(handle, &SAVE_KEY, &blob)), Vec::new()));
            }
            assert!(vm::free(handle), "{}", c["name"]);
            out
        }
        k => panic!("unknown case kind {k}"),
    }
}

fn doc<T: serde::Serialize>(d: &T) -> String {
    serde_json::to_string(d).expect("documents serialise")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name} (see the module docs)"))
}

/// Runs the node driver with a deadline; its stdout is the result document.
fn run_node(wasm: &str, cases_path: &std::path::Path) -> Value {
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/wasm_parity.mjs");
    let mut child = Command::new("node").args([script, wasm, cases_path.to_str().unwrap()]).stdout(Stdio::piped()).spawn().expect("node on PATH");
    let mut stdout = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stdout.read_to_end(&mut buf).map(|_| buf)
    });
    let deadline = Instant::now() + Duration::from_secs(600);
    let status = loop {
        if let Some(st) = child.try_wait().expect("wait on node") {
            break st;
        }
        if Instant::now() > deadline {
            child.kill().expect("kill node");
            panic!("node did not finish in 600 s");
        }
        std::thread::park_timeout(Duration::from_millis(100));
    };
    let out = reader.join().unwrap().expect("node stdout");
    assert!(status.success(), "node failed: {status}");
    serde_json::from_slice(&out).expect("node prints one JSON document")
}

#[test]
#[ignore = "needs MEW_WASM (a built mew.wasm), MEW_IOS_MANIFEST and node"]
fn wasm_answers_every_studio_request_with_the_native_bytes() {
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(env("MEW_IOS_MANIFEST")).unwrap()).unwrap();
    let mut cases = golden_cases(&manifest);
    let goldens = cases.len();
    cases.extend(host_cases());
    cases.extend(studio_cases());
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("wasm_parity_cases.json");
    std::fs::write(&path, serde_json::to_vec(&cases).unwrap()).unwrap();
    let result = run_node(&env("MEW_WASM"), &path);
    assert_eq!(result["imports"], json!([]), "mew.wasm must import nothing (G-20)");
    let wasm_cases = result["cases"].as_array().unwrap();
    assert_eq!(wasm_cases.len(), cases.len());
    let (mut calls, mut mdl_lists, mut golden_hits) = (0, 0, 0);
    let golden_dir = std::env::var("MEW_GOLDENS").ok();
    for (i, (c, w)) in cases.iter().zip(wasm_cases).enumerate() {
        let name = c["name"].as_str().unwrap();
        let ours = native(c);
        let theirs = w["outputs"].as_array().unwrap();
        assert_eq!(ours.len(), theirs.len(), "{name}: call count");
        for (k, ((json, tail), t)) in ours.iter().zip(theirs).enumerate() {
            assert_eq!(json, t["json"].as_str().unwrap(), "{name} call {k}: JSON differs");
            assert_eq!(hex(&sha256(tail)), t["tail_sha256"].as_str().unwrap(), "{name} call {k}: bytes differ");
            calls += 1;
            mdl_lists += usize::from(tail.starts_with(b"MDL1"));
        }
        if let (true, Some(dir)) = (i < goldens, &golden_dir) {
            let golden = std::fs::read(format!("{dir}/{name}.mdl")).unwrap_or_else(|e| panic!("{name}.mdl: {e}"));
            golden_hits += usize::from(golden == ours[0].1);
        }
    }
    eprintln!(
        "wasm parity: {} cases, {calls} calls, {mdl_lists} MDL1 lists byte-identical; checked-in goldens equal to native: {golden_hits}/{goldens}; exports {}",
        cases.len(),
        result["exports"]
    );
}
