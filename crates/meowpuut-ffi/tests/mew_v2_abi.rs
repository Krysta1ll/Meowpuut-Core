//! The Mew v2 ABI draft in `include/meowpuut.h` (`MEOWPUUT_MEW_V2_DRAFT`, frozen in C0) against the offset tables of
//! docs/mew/LAYOUT.md §3, THM.md and MDL1.md §13: `mew_v2_abi.c` `_Static_assert`s every offset and is compiled
//! syntax-only with the system `cc` (skipped when there is none, or off LP64). No symbol is exported yet.
//! Run: cargo test -p meowpuut-ffi --test mew_v2_abi

use std::path::PathBuf;
use std::process::Command;

const HEADER: &str = include_str!("../include/meowpuut.h");

#[test]
fn the_draft_lives_inside_the_kdl_section_and_nothing_exports_it() {
    let kdl = HEADER.find("#ifdef MEOWPUUT_KDL\n").expect("kdl section");
    let kdl_end = HEADER.find("#endif // MEOWPUUT_KDL\n").expect("kdl end");
    let open = HEADER.find("#ifdef MEOWPUUT_MEW_V2_DRAFT\n").expect("draft guard");
    let close = HEADER.find("#endif // MEOWPUUT_MEW_V2_DRAFT\n").expect("draft end");
    assert!(kdl < open && open < close && close < kdl_end);
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    for name in ["mkd_thm_open", "mkd_layout_resolve", "mkd_build_thm", "mkd_build_thm_studio", "mkd_abi_version", "mkd_eval_anim_key2"] {
        assert!(HEADER[open..close].contains(name), "{name} declared in the draft");
        for entry in std::fs::read_dir(&src).unwrap() {
            let path = entry.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            assert!(!text.contains(&format!("fn {name}(")), "{name} implemented in {} before C2 lifts the draft", path.display());
        }
    }
}

#[test]
fn the_draft_offsets_match_the_docs() {
    if cfg!(not(target_pointer_width = "64")) {
        eprintln!("offset tables are LP64; skipping");
        return;
    }
    if Command::new("cc").arg("--version").output().is_err() {
        eprintln!("no C compiler; skipping");
        return;
    }
    let c = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/mew_v2_abi.c");
    let out = Command::new("cc").args(["-std=c11", "-fsyntax-only", "-Wall", "-Werror"]).arg(&c).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
