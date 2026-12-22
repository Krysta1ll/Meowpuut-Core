//! Writes `profiles/<id>.json` (the website preview's device profiles, `profile.rs`) from the
//! parity capture manifests: one light capture per layout state of one skin, keys verbatim.
//!
//! `cargo run -p meowpuut-kdl --example kdl_profiles -- <ios-manifest.json> <android-manifest.json> <out-dir>`

use std::fs;
use std::path::Path;

use meowpuut_kdl::profile::STATES;
use serde_json::{json, Value};

/// `(profile id, manifest index in argv, skin whose captures it takes)`.
const SOURCES: [(&str, usize, &str); 2] = [("iphone-17-pro-max", 1, "current"), ("android-pixel-9", 2, "classic")];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, _, _, out] = args.as_slice() else { panic!("usage: kdl_profiles <ios-manifest.json> <android-manifest.json> <out-dir>") };
    for (id, arg, skin) in SOURCES {
        let path = &args[arg];
        let manifest: Value = serde_json::from_slice(&fs::read(path).expect("read manifest")).expect("manifest json");
        let caps = manifest["captures"].as_array().expect("manifest captures");
        let mut states = serde_json::Map::new();
        for state in STATES {
            let cap = caps
                .iter()
                .find(|c| c["theme"] == skin && c["state"] == state && c["appearance"] == "light")
                .unwrap_or_else(|| panic!("{path}: no light `{state}` capture of `{skin}`"));
            // iOS writes `width`/`height`, Android `widthPx`/`heightPx`; both are pixels.
            let w = cap.get("width").or_else(|| cap.get("widthPx")).expect("capture width");
            let h = cap.get("height").or_else(|| cap.get("heightPx")).expect("capture height");
            states.insert(state.into(), json!({ "width": w, "height": h, "scale": cap["scale"], "keys": cap["keys"] }));
        }
        let profile = json!({
            "id": id,
            "source": { "platform": manifest["platform"], "appCommit": manifest["appCommit"], "coreCommit": manifest["coreCommit"], "skin": skin },
            "states": states,
        });
        let file = Path::new(out).join(format!("{id}.json"));
        fs::write(&file, serde_json::to_vec_pretty(&profile).expect("json")).expect("write profile");
        println!("{id} <- {path} ({skin}) -> {}", file.display());
    }
}
