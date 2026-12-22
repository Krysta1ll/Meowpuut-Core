//! `import_slot`: an import never replaces a theme the user has since changed, and never duplicates one they have not.

use meowpuut_studio_api::dispatch;
use serde_json::{json, Value};

const SOURCE: &str = "@meow 8.0 for keyboard.theme\n\n\
palette light {\n  deck: #EFE6DE -> #E3D9D0 @ 180deg\n  bar: #F4EEE8 ink #2B2520 / #7A7068\n}\n\n\
layout {\n  for zhuyin {\n    place slot=0.0: 5% 0row 1u 1row\n  }\n}\n";

fn ask(req: Value) -> Value {
    let a = dispatch(req.to_string().as_bytes());
    assert_eq!(a.code, 0, "{}", a.body);
    a.body
}

/// The themes a phone has, as `[{id, theme_json, program}]`, with the install an app makes of an answer.
struct Phone(Vec<Value>);

impl Phone {
    fn import_named(&mut self, name: Option<&str>) -> Value {
        let parsed = ask(json!({ "op": "parse_theme", "source": SOURCE }));
        let mut req = json!({ "op": "import_slot", "theme_json": parsed["theme_json"], "program": SOURCE, "installed": self.0 });
        if let Some(name) = name {
            req["name"] = json!(name);
        }
        let slot = ask(req);
        assert_eq!(slot["ok"], true, "{slot}");
        let held = self.0.iter().any(|t| t["id"] == slot["id"]);
        assert_eq!(slot["reuse"], held, "a new theme never takes an id that is in use: {slot}");
        if !held {
            self.0.push(json!({ "id": slot["id"], "theme_json": slot["theme_json"], "program": SOURCE }));
        }
        slot
    }

    fn import(&mut self) -> Value {
        self.import_named(None)
    }
}

fn renamed(theme_json: &Value, name: &str) -> Value {
    let mut theme: Value = serde_json::from_str(theme_json.as_str().expect("text")).expect("theme_json parses");
    theme["meta"]["name"] = json!(name);
    json!(theme.to_string())
}

#[test]
fn an_untouched_copy_is_reused_and_a_changed_one_is_left_alone() {
    let mut phone = Phone(Vec::new());
    let first = phone.import();
    let parsed = ask(json!({ "op": "parse_theme", "source": SOURCE }));
    assert_eq!(first["theme_json"], parsed["theme_json"], "the first import keeps the id it always had");
    assert_eq!(phone.import()["id"], first["id"]);

    // The scoped rules are in no hash: only the program tells the edited copy from the import.
    phone.0[0]["program"] = json!(SOURCE.replace("5% 0row", "8% 0row"));
    let second = phone.import();
    assert_ne!(second["id"], first["id"]);
    assert_ne!(second["name"], first["name"], "two unnamed themes can be told apart");
    let theme: Value = serde_json::from_str(second["theme_json"].as_str().expect("text")).expect("parses");
    assert_eq!((&theme["meta"]["id"], &theme["meta"]["name"]), (&second["id"], &second["name"]));

    // The untouched second copy is the one reused, also after the first is gone and its id is free.
    assert_eq!(phone.import()["id"], second["id"]);
    phone.0.remove(0);
    assert_eq!(phone.import()["id"], second["id"]);

    // Renamed, redrawn without its program: each is the user's own now.
    phone.0[0]["theme_json"] = renamed(&phone.0[0]["theme_json"], "我的");
    let third = phone.import();
    phone.0.iter_mut().find(|t| t["id"] == third["id"]).expect("installed")["program"] = Value::Null;
    phone.import();
    assert_eq!(phone.0.len(), 3);
}

#[test]
fn a_shipped_theme_keeps_its_own_name_in_every_copy() {
    let mut phone = Phone(Vec::new());
    let first = phone.import_named(Some("雨落荷塘"));
    assert_eq!(first["name"], "雨落荷塘");
    assert_eq!(phone.import_named(Some("雨落荷塘"))["id"], first["id"]);
    phone.0[0]["program"] = Value::Null;
    let second = phone.import_named(Some("雨落荷塘"));
    assert!(second["id"] != first["id"] && second["name"] == "雨落荷塘", "{second}");
}

/// A theme.json recipe keeps the id its author gave it, which can be any theme's on this phone.
#[test]
fn a_pasted_recipe_does_not_take_over_the_theme_whose_id_it_names() {
    let parsed = ask(json!({ "op": "parse_theme", "source": SOURCE }));
    let mut recipe: Value = serde_json::from_str(parsed["theme_json"].as_str().expect("text")).expect("parses");
    recipe["meta"]["id"] = json!("my_theme");
    recipe["meta"]["name"] = json!("春天");
    let text = format!("給你：\n```json\n{recipe}\n```");
    let free = ask(json!({ "op": "import_slot", "text": text, "installed": [] }));
    assert_eq!((&free["id"], &free["reuse"]), (&json!("my_theme"), &json!(false)), "{free}");

    let mine = json!({ "id": "my_theme", "theme_json": "{}", "program": null });
    let beside = ask(json!({ "op": "import_slot", "text": text, "installed": [mine] }));
    assert!(beside["id"] != "my_theme" && beside["name"] == "春天" && beside["reuse"] == false, "{beside}");
    let same = json!({ "id": "my_theme", "theme_json": free["theme_json"], "program": null });
    assert_eq!(ask(json!({ "op": "import_slot", "text": text, "installed": [same] }))["reuse"], true);

    let refused = ask(json!({ "op": "import_slot", "text": "{ \"meta\": 1", "installed": [] }));
    assert!(refused["ok"] == false && refused["code"].is_i64(), "{refused}");
    assert_ne!(dispatch(json!({ "op": "import_slot", "installed": [] }).to_string().as_bytes()).code, 0);
}
