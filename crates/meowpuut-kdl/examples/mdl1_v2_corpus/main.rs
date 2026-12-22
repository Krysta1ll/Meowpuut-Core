//! Writes the MDL1 v2 conformance corpus (`Tests/mdl1-v2/`, `Engine/Tests/mdl1-v2` in the apps).
//!
//! `cargo run -p meowpuut-kdl --example mdl1_v2_corpus [-- <out-dir>]`
//!
//! `tests/mdl1_v2_corpus.rs` regenerates it in memory and asserts the committed files are
//! byte-identical, so a Core change that moves a golden fails until this is re-run.

mod corpus;
mod vectors;

use std::path::PathBuf;

fn main() {
    let out = std::env::args().nth(1).map_or_else(corpus::default_dir, PathBuf::from);
    let files = corpus::generate();
    for (rel, bytes) in &files {
        let path = out.join(rel);
        std::fs::create_dir_all(path.parent().expect("corpus paths have a parent"))
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        std::fs::write(&path, bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }
    println!("{} files -> {}", files.len(), out.display());
}
