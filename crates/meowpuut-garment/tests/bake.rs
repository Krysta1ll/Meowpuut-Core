//! O6 (the bake is the same bits on any thread count) and one tiny pattern
//! per `E-BAKE` code, on the hand-made fixture cats.

use std::sync::atomic::AtomicBool;

use meowpuut_garment::{bake, body, fixture, Baked, Code, Failure};
use meowpuut_script::outfit::tables::Cat;
use meowpuut_script::ParamOverrides;

const CAPE: &str = include_str!("../../meowpuut-script/tests/corpus/docs/OUTFITS-01.meow");

fn run(src: &str, threads: Option<usize>) -> Result<Baked, Failure> {
    let bodies = [fixture::body(Cat::Mimimo), fixture::body(Cat::Momo)];
    let measures = bodies.each_ref().map(|b| b.measures());
    let patterns = meowpuut_script::evaluate_pattern(src, &ParamOverrides::default(), &measures).expect("the pattern checks").value;
    bake(src, &patterns, &bodies, threads, &mut |_| {}, &AtomicBool::new(false))
}

/// A pack from before the dress pose is turned away by its version, not
/// misread: version 1 had no dress pose and no measurements.
#[test]
fn a_version_1_pack_is_rejected() {
    let mut v1 = fixture::bytes(Cat::Momo);
    v1[4..6].copy_from_slice(&1u16.to_le_bytes());
    let err = body::parse(&v1).expect_err("a version 1 pack");
    assert!(err.contains("version 1") && err.contains("export_clip_samples.py"), "{err}");
}

fn fails_with(src: &str) -> Code {
    match run(src, None) {
        Err(Failure::Bake(e)) => e.code,
        other => panic!("expected a bake error, got {other:?}"),
    }
}

/// A one-cat pattern: header, one cloth, then `body`.
fn tiny(slot: &str, preset: &str, body: &str) -> String {
    format!("@meow 8.0 for pet.pattern\n\ngarment {{\n  name: \"小樣\"\n  slot: {slot}\n  for: mimimo\n  regions: shell\n}}\n\ncloth c {{\n  preset: {preset}\n}}\n\n{body}")
}

/// A strip a quarter of the neck long sewn end to end: it curls into a loop
/// beside the neck and bakes through every stage.
fn ring() -> String {
    tiny(
        "neck",
        "vinyl",
        "panel band(a, top, b, bottom) {
  region: shell
  cloth: c
  place: neck_ring at 0.5 0.5 turn 0
  path.move(0, 0)
  path.edge(a)
  path.line(0, 2)
  path.edge(top)
  path.line(body.neck / 4, 2)
  path.edge(b)
  path.line(body.neck / 4, 0)
  path.edge(bottom)
  path.close()
}

seam band.a ~ band.b
",
    )
}

#[test]
fn o6_the_same_bits_on_one_and_eight_threads() {
    let one = run(&ring(), Some(1)).expect("the loop bakes");
    assert_eq!(Ok(one), run(&ring(), Some(8)));
    assert_eq!(run(CAPE, Some(1)), run(CAPE, Some(8)));
}

#[test]
fn e_bake_001_panels_pinned_too_far_apart_to_meet() {
    let src = tiny(
        "body",
        "vinyl",
        "fn piece() {
  path.move(-4, 0)
  path.edge(held)
  path.line(4, 0)
  path.edge(join)
  path.line(4, 2)
  path.edge(top)
  path.line(-4, 2)
  path.edge(side)
  path.close()
}

panel fore(held, join, top, side) {
  region: shell
  cloth: c
  place: back at 0.5 0.1 turn 0
  piece()
}

panel hind(held, join, top, side) {
  region: shell
  cloth: c
  place: back at 0.5 0.9 turn 0
  piece()
}

seam fore.join ~ hind.join
pin fore.held to Neck
pin hind.held to Pelvis
",
    );
    assert_eq!(fails_with(&src), Code::Seam);
}

#[test]
fn e_bake_002_a_stiff_sheet_off_a_close_fitting_slot() {
    let src = tiny(
        "body",
        "vinyl",
        "panel sheet(rim) {
  region: shell
  cloth: c
  place: back at 0.5 0.5 turn 0
  path.move(-8, 0)
  path.edge(rim)
  path.line(8, 0)
  path.line(8, 16)
  path.line(-8, 16)
  path.close()
}
",
    );
    assert_eq!(fails_with(&src), Code::Band);
}

#[test]
fn e_bake_003_a_sleeve_pinned_down_the_whole_tail() {
    let src = tiny(
        "tail",
        "cotton",
        "panel sleeve(root, side, tip, other) {
  region: shell
  cloth: c
  place: tail_ring at 0.5 0.1 turn 0
  path.move(0, 0)
  path.edge(root)
  path.line(3, 0)
  path.edge(side)
  path.line(3, 3)
  path.edge(tip)
  path.line(0, 3)
  path.edge(other)
  path.close()
}

pin sleeve.root to Tail_1
pin sleeve.tip to Tail_6
",
    );
    assert_eq!(fails_with(&src), Code::Stretch);
}

#[test]
fn e_bake_004_a_veil_over_the_eyes() {
    let src = tiny(
        "head",
        "cotton",
        "panel veil(rim) {
  region: shell
  cloth: c
  place: head_top at 0.5 0.1 turn 0
  path.move(-body.head / 4, -10)
  path.edge(rim)
  path.line(body.head / 4, -10)
  path.line(body.head / 4, 4)
  path.line(-body.head / 4, 4)
  path.close()
}
",
    );
    assert_eq!(fails_with(&src), Code::Pose);
}

#[test]
fn e_bake_005_more_cloth_than_the_drape_affords() {
    let mut body = "fn square() {
  path.move(0, 0)
  path.edge(w)
  path.line(0, 30)
  path.edge(n)
  path.line(29, 30)
  path.edge(e)
  path.line(29, 0)
  path.edge(s)
  path.close()
}
"
    .to_string();
    for k in 1..=6 {
        body += &format!("\npanel p{k}(w, n, e, s) {{\n  region: shell\n  cloth: c\n  place: back at 0.5 0.5 turn 0\n  square()\n}}\n");
    }
    for k in 1..6 {
        body += &format!("seam p{k}.e ~ p{}.w\n", k + 1);
    }
    assert_eq!(fails_with(&tiny("body", "cotton", &body)), Code::Budget);
}
