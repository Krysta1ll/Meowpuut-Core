//! G-21/G-22 acceptance in Core (PET_OUTFIT §4): O1 the grant matrix, O2 the
//! tables against their TOML, O3 `MOF1` bytes of the spec examples, O5 one
//! smallest counter-example per `E-OUT-*` and `E-PAT-*` code.

use meowpuut_script::host::table::pet_matrix_holds;
use meowpuut_script::host::{Cap, CapSet, HostId, Tier, ViewRule, PROFILES};
use meowpuut_script::outfit::tables::{Cat, For, Measures, Slot, GARMENTS_FNV};
use meowpuut_script::outfit::{mof1, GarInfo};
use meowpuut_script::{check, compile_outfit, evaluate_pattern, Code, ParamOverrides, Report};

fn fnv1a(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811C_9DC5u32, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193))
}

#[test]
fn o1_pet_hosts_grant_exactly_their_column() {
    let outfit = HostId::PetOutfit.profile();
    let pattern = HostId::PetPattern.profile();
    assert_eq!(outfit.caps, CapSet::of(&[Cap::Kit, Cap::Asset]));
    assert_eq!(pattern.caps, CapSet::of(&[Cap::Path, Cap::Body]));
    for p in [outfit, pattern] {
        assert!(!p.typing_signals && p.max_tier == Tier::T1 && p.events.is_empty() && p.views == ViewRule::None, "{}", p.id);
    }
    // Only the pet hosts grant `path` or `body`; no pet host gains another grant.
    for p in PROFILES.iter().filter(|p| !p.id.starts_with("pet.")) {
        assert!(!p.caps.contains(Cap::Path) && !p.caps.contains(Cap::Body), "{}", p.id);
    }
    let mut broken = *outfit;
    broken.caps = broken.caps.with(Cap::Draw);
    assert!(!pet_matrix_holds(&[broken]));
    let mut broken = *HostId::KeyboardCanvas.profile();
    broken.caps = broken.caps.with(Cap::Body);
    assert!(!pet_matrix_holds(&[broken]));
    assert!(pet_matrix_holds(&PROFILES));
}

#[test]
fn o2_tables_match_their_toml() {
    assert_eq!(fnv1a(include_bytes!("../data/outfits/GARMENTS.toml")), GARMENTS_FNV);
}

/// The illustrative hash of OUTFITS §1.6 `outer`, as if the cape were baked.
const CAPE: &str = "3f9c0d6b1e2a4c5d8e7f6a5b4c3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d";

fn cape(tris: u32) -> GarInfo {
    let mut hash = [0u8; 32];
    for (i, b) in hash.iter_mut().enumerate() {
        *b = u8::from_str_radix(&CAPE[i * 2..i * 2 + 2], 16).unwrap();
    }
    GarInfo {
        hash,
        slot: Slot::Outer,
        cats: For::Both,
        regions: vec!["shell".into(), "hood".into(), "lining".into()],
        tris,
        verts: 2400,
        bytes: 700_000,
        springs: 2,
        spring_bones: 4,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// O3: the `MOF1` of each spec example, byte for byte (SHA-256 = the outfit
/// id; the full bytes of the shortest).
#[test]
fn o3_mof1_bytes_of_the_spec_examples() {
    let examples: [(&str, &str); 5] = [
        ("PET_OUTFIT §2.10 body", include_str!("corpus/docs/PET_OUTFIT-01.meow")),
        ("OUTFITS §1.6 head", include_str!("outfit/head.meow")),
        ("OUTFITS §1.6 neck", include_str!("outfit/neck.meow")),
        ("OUTFITS §1.6 tail", include_str!("outfit/tail.meow")),
        ("OUTFITS §1.6 outer", include_str!("outfit/outer.meow")),
    ];
    let want = [
        "49d9ebcea7f6cdb8ce71a952c592f8e0a43b78be407c921e0f7dfc0fea75c89a",
        "c1cc06d1898b235edb13aef9703c7fe02e0b7a66640d56d9d8ef666af711499b",
        "f677931b4e04b6680971db9a8fe241b43337792bc1a1b004455b2d0a1f6b1b83",
        "ca999a3a4311f68cb7b62b5da90f3bd3b7d3fb2b1706ae643f339c039e26ba6e",
        "1885cef8aa0c5b7e88cd9ad2ce150bc1efba6535d830f8fb3b3a3b70c9ec4538",
        "4d4f463101000200000ce99b99e889b2e79fade8a5aa0105000500cd4c000000000000000000000200000000000102b89e0200000000900100000000e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b8558cd007035de9457d9ef96d0361563a9b5c6fef07e4ec343cfa14577cb471bc7d",
    ];
    let gars = [cape(3000)];
    let mut got = Vec::new();
    for (name, source) in examples {
        let out = compile_outfit(source, &ParamOverrides::default(), &gars).unwrap_or_else(|r| panic!("{name}: {:?}", r.diagnostics));
        let record = mof1::decode(&out.value).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(&out.value[out.value.len() - 32..], &record.id);
        got.push(hex(&record.id));
    }
    let feet = include_str!("outfit/feet.meow");
    let bytes = compile_outfit(feet, &ParamOverrides::default(), &[]).unwrap_or_else(|r| panic!("feet: {:?}", r.diagnostics)).value;
    got.push(hex(&bytes));
    assert_eq!(got, want);
}

/// Stand-in measurements, cm; the real ones come from the cats' body packs.
const BODIES: [Measures; 2] = [
    Measures { cat: Cat::Mimimo, cm: [22.0, 36.0, 32.0, 42.0, 11.0, 13.0, 18.0, 22.0, 9.0, 8.0, 27.0, 4.5] },
    Measures { cat: Cat::Momo, cm: [18.37, 30.06, 26.72, 35.07, 9.185, 10.855, 15.03, 18.37, 7.515, 6.68, 22.545, 3.7575] },
];

#[test]
fn the_pattern_example_runs_for_both_cats() {
    let source = include_str!("corpus/docs/OUTFITS-01.meow");
    let out = evaluate_pattern(source, &ParamOverrides::default(), &BODIES).unwrap_or_else(|r| panic!("{:?}", r.diagnostics));
    assert_eq!(out.value.iter().map(|p| p.cat).collect::<Vec<_>>(), [Cat::Mimimo, Cat::Momo]);
    // Only the cats it has measurements for are cut.
    let one = evaluate_pattern(source, &ParamOverrides::default(), &BODIES[1..]).unwrap_or_else(|r| panic!("{:?}", r.diagnostics));
    assert_eq!(one.value.iter().map(|p| p.cat).collect::<Vec<_>>(), [Cat::Momo]);
}

const OUTFIT: &str = "@meow 8.0 for pet.outfit\noutfit {\n  name: \"測試\"\n  for: both\n}\nfn c(uv: vec2) -> color { return #FF0000 }\nfabric f {\n  color: use c\n  response: matte\n  shade: 0.6\n}\n";
const HAT: &str = "wear head {\n  base: hat.beret\n  main: f\n  tip: f\n}\n";
const IMAGE: &str = "let photo = asset.image(\"img:0000000000000000000000000000000000000000000000000000000000000000\")\n";

const PATTERN_HEAD: &str = "@meow 8.0 for pet.pattern\ngarment {\n  name: \"方巾\"\n  slot: neck\n  for: both\n  regions: main\n}\ncloth c {\n  preset: cotton\n}\n";
const SQUARE: &str = "panel a(top, right, bottom, left) {\n  region: main\n  cloth: c\n  place: neck_ring at 0.5 0.5 turn 0\n  path.move(0, 0)\n  path.edge(top)\n  path.line(10, 0)\n  path.edge(right)\n  path.line(10, 10)\n  path.edge(bottom)\n  path.line(0, 10)\n  path.edge(left)\n  path.close()\n}\n";
const SEAM: &str = "seam a.left ~ a.right flip\n";

fn outfit(rest: &str) -> String {
    format!("{OUTFIT}{rest}")
}

fn pattern(rest: &str) -> String {
    format!("{PATTERN_HEAD}{rest}")
}

#[test]
fn o5_each_code_has_a_counter_example() {
    let square = |w: &str| SQUARE.replace("path.line(10, 0)", &format!("path.line({w}, 0)")).replace("path.line(10, 10)", &format!("path.line({w}, 10)"));
    let cases: Vec<(Code, String)> = vec![
        (Code::EOut001, outfit("wear head {\n  base: hat.nope\n  main: f\n}\n")),
        (Code::EOut002, outfit("wear body {\n  base: hat.beret\n  main: f\n  tip: f\n}\n")),
        (Code::EOut003, outfit("wear head {\n  base: hat.beret\n  shape: brim 0.5\n  main: f\n  tip: f\n}\n")),
        (Code::EOut004, outfit(&format!("{HAT}{HAT}"))),
        (Code::EOut005, outfit("wear head {\n  base: hat.beret\n  main: f\n}\n")),
        (Code::EOut006, outfit(&HAT.replace("tip: f", "tip: f\n  sway: 0.5"))),
        (
            Code::EOut007,
            outfit(&format!(
                "fn busy(uv: vec2) -> color {{\n  var s = 0.0\n  for i in 0..40 {{\n    s += sin(uv.x * i)\n  }}\n  return mix(#000000, #FFFFFF, s)\n}}\nfabric g {{\n  color: use busy\n  response: matte\n  shade: 0.6\n}}\n{HAT}"
            )),
        ),
        (
            Code::EOut008,
            outfit(&format!(
                "{}{HAT}",
                ["g", "h", "i", "j"].iter().map(|n| format!("fabric {n} {{\n  color: use c\n  response: matte\n  shade: 0.6\n}}\n")).collect::<String>()
            )),
        ),
        (Code::EOut009, format!("@meow 8.0 for pet.outfit\nfn c(uv: vec2) -> color {{ return #FF0000 }}\nfabric f {{\n  color: use c\n  response: matte\n  shade: 0.6\n}}\n{HAT}")),
        (Code::EOut011, outfit(&format!("{IMAGE}{}", HAT.replace("tip: f", "tip: f\n  print: photo at tip scale 4 offset 0 0 rotate 0")))),
        (Code::EPat001, pattern(&format!("{}{SEAM}", SQUARE.replace("  path.close()\n", "")))),
        (Code::EPat002, pattern(&format!("{}{SEAM}", SQUARE.replace("path.line(10, 10)", "path.line(0, 10)").replace("path.line(0, 10)\n  path.edge(left)", "path.line(10, 10)\n  path.edge(left)")))),
        (Code::EPat003, pattern(&format!("{SQUARE}seam a.nope ~ a.right flip\n"))),
        (Code::EPat004, pattern(&format!("{SQUARE}seam a.left ~ a.right gather 1.5\n"))),
        (Code::EPat005, pattern(&format!("{SQUARE}{SEAM}seam a.left ~ a.top\n"))),
        (Code::EPat006, pattern(&format!("{}{SEAM}", square("40")))),
        (Code::EPat007, pattern(&format!("let w = body.tummy\n{SQUARE}{SEAM}"))),
        (Code::EPat008, pattern(&format!("{}{SEAM}", SQUARE.replace("neck_ring", "nowhere")))),
        (Code::EPat009, pattern(&format!("cloth d {{\n  preset: cotton\n  weight: 900\n}}\n{SQUARE}{SEAM}"))),
        (Code::EPat010, pattern(&format!("{SQUARE}{}{SEAM}", SQUARE.replace("panel a(", "panel b(")))),
    ];
    // A pattern is cut, and its geometry checked, only against a cat's measurements.
    let report = |source: &str| -> Report {
        if source.starts_with(PATTERN_HEAD) {
            evaluate_pattern(source, &ParamOverrides::default(), &BODIES).map_or_else(|r| *r, |o| o.report)
        } else {
            check(source, None)
        }
    };
    // The bases are clean, so each case fails for its own reason.
    assert!(!report(&outfit(HAT)).has_errors(), "{:?}", report(&outfit(HAT)).diagnostics);
    assert!(!report(&pattern(&format!("{SQUARE}{SEAM}"))).has_errors(), "{:?}", report(&pattern(&format!("{SQUARE}{SEAM}"))).diagnostics);
    let mut covered = Vec::new();
    for (code, source) in &cases {
        let report = report(source);
        let hit = report.diagnostics.iter().find(|d| d.code == *code);
        let d = hit.unwrap_or_else(|| panic!("{code}: {:?}\n{source}", report.diagnostics));
        assert!(d.expected.is_some() || d.fix.is_some() || d.message.chars().any(|c| c.is_ascii_digit()), "{code} has no hint: {d:?}");
        covered.push(*code);
    }
    // E-OUT-010: a baked garment over the per-item budget.
    let over = outfit("wear outer {\n  base: gar:3f9c0d6b1e2a4c5d8e7f6a5b4c3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d\n  shell: f\n  hood: f\n  lining: f\n}\n");
    assert!(compile_outfit(&over, &ParamOverrides::default(), &[cape(3000)]).is_ok());
    let report = compile_outfit(&over, &ParamOverrides::default(), &[cape(5000)]).expect_err("over budget");
    assert!(report.diagnostics.iter().any(|d| d.code == Code::EOut010 && d.message.contains("5000")), "{:?}", report.diagnostics);
    covered.push(Code::EOut010);
    let all: Vec<Code> = Code::ALL.iter().copied().filter(|c| c.as_str().starts_with("E-OUT-") || c.as_str().starts_with("E-PAT-")).collect();
    covered.sort();
    assert_eq!(covered, all);
}

