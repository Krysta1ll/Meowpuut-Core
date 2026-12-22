//! Bakes the OUTFITS §2.6 rain cape on the fixture cats (or real packs) and prints the
//! `MGA1` SHA-256 (the O6 determinism value) and the bake time.
//!
//! `bake_cape [--threads N] [--bodies DIR] [--fixtures DIR] [--out FILE]`:
//! `--bodies` bakes on the packs in DIR instead of the fixtures,
//! `--fixtures` only writes `mimimo.mgb1` / `momo.mgb1` (what the wasm check
//! loads) and exits, `--out` the asset.

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use meowpuut_garment::{bake, body, fixture, Failure};
use meowpuut_script::outfit::tables::Cat;
use meowpuut_script::ParamOverrides;

const CAPE: &str = include_str!("../../meowpuut-script/tests/corpus/docs/OUTFITS-01.meow");

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let value = |flag: &str| args.iter().position(|a| a == flag).map(|i| args[i + 1].clone());
    let threads = value("--threads").map(|n| n.parse().expect("--threads takes a number"));
    if let Some(dir) = value("--fixtures") {
        for cat in Cat::ALL {
            std::fs::write(format!("{dir}/{}.mgb1", cat.name()), fixture::bytes(cat)).expect("the fixture directory is writable");
        }
        // Writing the inputs must not hang on a native bake: a failing bake
        // exited 1 here and CI never reached the wasm bake it feeds.
        return;
    }
    // `--bodies DIR` bakes on DIR/mimimo.mgb1 and DIR/momo.mgb1 (the real
    // cats from Meowpuut-Pets) instead of the fixtures.
    let bodies = Cat::ALL.map(|cat| match value("--bodies") {
        Some(dir) => {
            let bytes = std::fs::read(format!("{dir}/{}.mgb1", cat.name())).expect("the body pack is readable");
            body::parse(&bytes).unwrap_or_else(|e| panic!("{}: {e}", cat.name()))
        }
        None => fixture::body(cat),
    });
    let measures = bodies.each_ref().map(|b| b.measures());
    let patterns = match meowpuut_script::evaluate_pattern(CAPE, &ParamOverrides::default(), &measures) {
        Ok(out) => out.value,
        Err(report) => {
            for d in &report.diagnostics {
                eprintln!("{} {}", d.code, d.message);
            }
            std::process::exit(1);
        }
    };
    // One bake of every cat: an MGA1 holds each cat its `for` names, so
    // `bake` refuses a single cat's pattern.
    let start = Instant::now();
    match bake(CAPE, &patterns, &bodies, threads, &mut |_| {}, &AtomicBool::new(false)) {
        Ok(baked) => {
            let i = &baked.info;
            eprintln!("both: {:.2} s, LOD0 {} tris {} verts, {} bytes resident, {} chains, {} bytes", start.elapsed().as_secs_f64(), i.tris, i.verts, i.bytes, i.springs, baked.mga1.len());
            if let Some(path) = value("--out") {
                std::fs::write(path, &baked.mga1).expect("the output path is writable");
            }
            println!("{}", baked.id.iter().map(|b| format!("{b:02x}")).collect::<String>());
        }
        Err(Failure::Bake(e)) => {
            eprintln!("both: {:.2} s, {} {} | {}", start.elapsed().as_secs_f64(), e.code.id(), e.message, e.hint);
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("both: {e:?}");
            std::process::exit(1);
        }
    }
}
