//! The committed MDL1 v2 corpus (`Tests/mdl1-v2/`) equals a fresh generation, byte for byte.
//! On a failure re-run `cargo run -p meowpuut-kdl --example mdl1_v2_corpus` and review the diff.

#[path = "../examples/mdl1_v2_corpus/corpus.rs"]
mod corpus;
#[path = "../examples/mdl1_v2_corpus/vectors.rs"]
mod vectors;

use std::collections::BTreeSet;
use std::path::Path;

fn committed(root: &Path, dir: &Path, out: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            committed(root, &path, out);
        } else {
            out.insert(path.strip_prefix(root).expect("under root").to_string_lossy().replace('\\', "/"));
        }
    }
}

#[test]
fn committed_corpus_equals_a_fresh_generation() {
    let root = corpus::default_dir();
    let files = corpus::generate();
    let mut stale = Vec::new();
    for (rel, bytes) in &files {
        if std::fs::read(root.join(rel)).ok().as_deref() != Some(bytes.as_slice()) {
            stale.push(rel.clone());
        }
    }
    let generated: BTreeSet<String> = files.iter().map(|(rel, _)| rel.clone()).collect();
    let mut on_disk = BTreeSet::new();
    committed(&root, &root, &mut on_disk);
    let extra: Vec<&String> = on_disk.difference(&generated).collect();
    assert!(stale.is_empty() && extra.is_empty(), "differs from a fresh generation: {stale:?}; not generated: {extra:?}");
}
