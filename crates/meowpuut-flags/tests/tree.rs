//! No tracked file of the repository holds a flag (round 2 review). Code, tests, data, docs and
//! scripts write one escaped (`\u{1F1E6}`, U+1F38C), the rule's own definition included, so a
//! flag that comes back with re-downloaded data or pasted text fails here. In a private fork the
//! same test also covers `closed/`. Compressed sources (the tracked `.xz` lexicon inputs) are not
//! text here and are not read; the lexicon checks cover what is built from them.

use std::path::Path;
use std::process::Command;

use meowpuut_flags::contains_flag;

#[test]
fn no_tracked_file_holds_a_flag() {
    // Read at run time: with a target dir shared by several worktrees a compile-time path would
    // name whichever worktree built the binary.
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
    let root = Path::new(&manifest).join("../..");
    let inside = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "--is-inside-work-tree"])
        .output()
        .expect("git runs");
    if !inside.status.success() {
        // An exported copy (tarball, `git archive`) has no file list to check.
        eprintln!("skipped: {} is not a git work tree", root.display());
        return;
    }
    let listed = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["ls-files", "-z"])
        .output()
        .expect("this test reads the file list from git");
    assert!(listed.status.success(), "git ls-files: {}", String::from_utf8_lossy(&listed.stderr));

    let mut seen_self = false;
    let mut flagged = Vec::new();
    for name in listed.stdout.split(|&b| b == 0).filter(|name| !name.is_empty()) {
        let name = std::str::from_utf8(name).expect("tracked paths are UTF-8");
        seen_self |= name == "crates/meowpuut-flags/tests/tree.rs";
        let path = root.join(name);
        // A file deleted in the working tree is not there to hold anything.
        match path.symlink_metadata() {
            Ok(meta) if meta.is_file() => {}
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => panic!("{name}: {e}"),
        }
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
        // Only text: in images, fonts and compressed data such bytes would be chance. The binary
        // lexicon is built from the text sources read here.
        let Ok(text) = std::str::from_utf8(&bytes) else { continue };
        if contains_flag(text) {
            flagged.push(name.to_string());
        }
    }
    assert!(seen_self, "{} is not the root of the repository holding this test", root.display());
    assert!(flagged.is_empty(), "tracked files holding a flag (write it escaped): {flagged:?}");
}
