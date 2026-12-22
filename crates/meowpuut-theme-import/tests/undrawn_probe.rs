//! M1 baseline: how many corpus themes install with an empty `undrawn` today, and what the rest wait for.
use std::collections::BTreeMap;
use meowpuut_kdl::builder::{compile_thm, ThmCompileOptions};
use meowpuut_script::ParamOverrides;
use meowpuut_theme_import::migrate::theme_json_to_mew;

#[test]
fn undrawn_baseline() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![root.join("Tests/import_corpus/golden-theme.json")];
    files.extend(std::fs::read_dir(root.join("crates/meowpuut-theme-import/tests/migrate")).unwrap().map(|e| e.unwrap().path()));
    let (mut empty, mut total) = (0, 0);
    let mut why: BTreeMap<String, usize> = BTreeMap::new();
    for f in files.iter().filter(|f| f.extension().is_some_and(|e| e == "json")) {
        let m = theme_json_to_mew(&std::fs::read(f).unwrap()).unwrap();
        // A shader whose changes with the clock the flash gate cannot bound (E-FLK-002, `pixel-custom.json`'s per-cell sparkle
        // re-rolled four times a second) is refused to install as Mew; it stays on the legacy path, which is not a probe's concern.
        let c = match compile_thm(&m.source, &ParamOverrides::default(), ThmCompileOptions::default()) {
            Ok(c) => c,
            Err(meowpuut_kdl::builder::ThmCompileError::Gate(g)) if g.code == meowpuut_script::Code::EFlk002 => {
                println!("refused by the flash gate: {}", f.display());
                continue;
            }
            Err(e) => panic!("{}: {e:?}", f.display()),
        };
        total += 1;
        if c.undrawn.is_empty() { empty += 1; }
        for u in &c.undrawn { *why.entry(format!("{u:?}")).or_default() += 1; }
    }
    println!("themes {total}, undrawn empty {empty}");
    for (k, v) in why { println!("{v}\t{k}"); }
}
