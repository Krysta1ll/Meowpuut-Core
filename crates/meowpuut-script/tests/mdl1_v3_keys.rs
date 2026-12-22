//! C5a: the v3 key ops (`SHADE_KEYS 0x55`, `KEY_FX 0x56`, `POPOVER_STYLE 0x5B`) and the §3.8 extensions of
//! `ANIM_*`, `GLYPH_RUN` and `IMAGE` (`docs/mew/MDL1.md` §3.7–§3.8), from the encoder.
//!
//! - Every golden is an encoder output, committed under `Tests/mdl1-v3-keys/golden/`; it decodes back to the fields
//!   that went in and validates as version 3.
//! - The fuzz corpus mutates the goldens deterministically and records Core's verdict for each list. It is exported
//!   as `Tests/mdl1-v3-keys/fuzz.json` and as Swift / Kotlin test data, so iOS and Android (I2 / A2) assert the same
//!   accept / reject on the same bytes.
//! - `MEW_BLESS=1` rewrites the committed files.
//!
//! Core's reference raster accepts these lists but draws none of the key ops (it skips them): the
//! `emit::keys::fx` tests of `meowpuut-kdl` pin that, so the gap shows there until a raster package lands them.

use std::fmt::Write as _;
use std::path::PathBuf;

use meowpuut_script::drawlist::{
    validate, validate_with_max_version, BudgetCfg, Encoder, ImageFit, ImageSampling, KeyFx, PopoverStyle,
    PopoverTarget, ShadeKey, ShapeKind, ValidateError, HEADER_LEN, OP_ANIM_KEY, OP_KEY_FX, OP_POP, OP_POPOVER_STYLE,
    OP_PUSH, OP_SHADE_KEYS, SHADE_KEYS_MAX, VERSION_V2, VERSION_V3,
};

const MAX_BYTES: usize = 1 << 20;
const MAX_OPS: u16 = 65_535;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Tests/mdl1-v3-keys")
}

fn enc() -> Encoder {
    Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME)
}

fn shade_key(i: u16) -> ShadeKey {
    let (row, col) = ((i / 10) as u8, (i % 10) as u8);
    ShadeKey {
        cx: 20.0 + 39.0 * f32::from(col),
        cy: 60.0 + 54.0 * f32::from(row % 4),
        w: 34.0,
        h: 44.0,
        angle: if i % 7 == 3 { 0.25 } else { 0.0 },
        param: 6.0,
        shape: if i % 5 == 4 { ShapeKind::Squircle } else { ShapeKind::RRect },
        role: (i % 4) as u8,
        row,
        col,
        key_index: i,
        is_util: i % 4 == 1,
        key_color: 0x3366_99FF ^ u32::from(i),
    }
}

fn key_fx(key_index: u16, press_style: u8) -> KeyFx {
    KeyFx {
        key_index,
        press_style,
        face_only: press_style == 3,
        legend_glow: press_style == 2,
        scale: (0.96, 0.92),
        pressed_text: (press_style != 0).then_some(0xFFFF_FFFF),
        glow_color: 0xFFCC_33CC,
        glow_radius: 8.0,
    }
}

fn popover(target: PopoverTarget) -> PopoverStyle {
    PopoverStyle {
        target,
        shape: ShapeKind::RRect,
        rise_curve: 2,
        tail_joins_key: target == PopoverTarget::Balloon,
        follow_key_angle: false,
        param: 10.0,
        fill: 0xFAFA_F5FF,
        fill_to: 0xE8E8_E0FF,
        text_color: 0x1919_19FF,
        highlight_fill: 0x3D7E_F2FF,
        shadow_color: 0x0000_0038,
        shadow_offset: (0.0, 1.5),
        shadow_blur: 2.5,
        rise_ms: 60.0,
        shader_id: 0,
    }
}

/// The goldens, `(name, list)`; each is a whole encoder output.
fn goldens() -> Vec<(&'static str, Vec<u8>)> {
    let mut out = Vec::new();
    let mut one = |name, f: &dyn Fn(&mut Encoder)| {
        let mut e = enc();
        f(&mut e);
        out.push((name, e.finish()));
    };
    one("shade_keys_one", &|e| assert!(e.shade_keys(4, &[shade_key(0)])));
    one("shade_keys_deck", &|e| {
        let keys: Vec<_> = (0..40).map(shade_key).collect();
        assert!(e.shade_keys(4, &keys));
    });
    one("shade_keys_ipad", &|e| {
        // over 64 keys: two ops
        let keys: Vec<_> = (0..70).map(shade_key).collect();
        assert!(e.shade_keys(4, &keys));
    });
    for (name, style) in [("key_fx_tint", 0), ("key_fx_scale", 1), ("key_fx_glow", 2), ("key_fx_stepped", 3), ("key_fx_open", 4)] {
        one(name, &move |e| {
            assert!(e.push());
            assert!(e.anim_key(0, 7, style, 0, [50.0, 40.0, 34.0, 44.0, 0.12, 0.13], [90.0, 0.94, 1.0, 0.0, 0.0, 0.0, 0.0], [0xFFFF_FFFF, 0xDDDD_DDFF, 0x3D7E_F2FF]));
            assert!(e.key_fx(&key_fx(7, style)));
            assert!(e.rrect(33.0, 18.0, 34.0, 44.0, 6.0, 0xFFFF_FFFF, Default::default()));
            assert!(e.pop());
        });
    }
    one("popover_all_targets", &|e| {
        for t in [PopoverTarget::Balloon, PopoverTarget::Alternates, PopoverTarget::LangMenu] {
            assert!(e.popover_style(&popover(t)));
        }
    });
    one("anim_ambient_v3_kinds", &|e| {
        for (kind, bind) in [(7, 5), (8, 6), (9, 7), (10, 0), (11, 0), (12, 0)] {
            assert!(e.push());
            assert!(e.anim_ambient(kind, bind, [201.0, 148.0, 1.0, 0.5, 0.0, 1.0]));
            assert!(e.rect(10.0, 10.0, 20.0, 20.0, 0xFF00_00FF, Default::default()));
            assert!(e.pop());
        }
    });
    one("glyph_run_sdf_atlas", &|e| {
        assert!(e.glyph_run(24.0, 0x1919_19FF, 0, 2, 0, 1, 0, true, 0.0, &[(0x6F22, 100.0, 50.0), (0x55B5, 130.0, 50.0)]));
    });
    one("image_slots_twenty", &|e| {
        for slot in [0u16, 4, 19] {
            assert!(e.image_def(slot, 64, 64, [slot as u8; 32]));
            assert!(e.image(slot, ImageFit::Cover, ImageSampling::Linear, 10.0 * f32::from(slot), 0.0, 40.0, 40.0, [0.0, 0.0, 1.0, 1.0], 1.0, 4.0));
        }
    });
    one("telemetry_two_no_particles", &|e| {
        assert!(e.anim_telemetry([1, 1, 0, 0], [0xFF00_00FF, 0x00FF_00FF], [1.0, 260.0, 0.0]));
        assert!(e.anim_telemetry([2, 0, 1, 0], [0xFF00_00FF, 0x00FF_00FF], [0.5, 400.0, 0.0]));
        assert!(e.popover_style(&popover(PopoverTarget::Balloon)));
    });
    out
}

fn v3(bytes: &[u8]) -> Result<(), ValidateError> {
    validate_with_max_version(bytes, MAX_BYTES, MAX_OPS, VERSION_V3).map(|_| ())
}

fn f32_at(p: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(p[at..at + 4].try_into().expect("4 bytes"))
}

fn u16_at(p: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([p[at], p[at + 1]])
}

fn u32_at(p: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(p[at..at + 4].try_into().expect("4 bytes"))
}

/// The ops of a list that validated at version 3 (the shipped `OpIter` validates at version 2).
fn ops(bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut at = HEADER_LEN;
    let mut out = Vec::new();
    while at < bytes.len() {
        let size = usize::from(u16_at(bytes, at + 2));
        out.push((bytes[at], bytes[at + 4..at + size].to_vec()));
        at += size;
    }
    out
}

#[test]
fn every_golden_is_a_valid_version_three_list() {
    for (name, bytes) in goldens() {
        assert_eq!(u16_at(&bytes, 4), VERSION_V3, "{name}: version");
        assert_eq!(v3(&bytes), Ok(()), "{name}");
        // and no replayer capped at version 2 takes it
        assert_eq!(validate_with_max_version(&bytes, MAX_BYTES, MAX_OPS, VERSION_V2).map(|_| ()), Err(ValidateError::UnsupportedVersion(VERSION_V3)), "{name}");
    }
}

#[test]
fn shade_keys_round_trip() {
    let keys: Vec<_> = (0..70).map(shade_key).collect();
    let mut e = enc();
    assert!(e.shade_keys(9, &keys));
    let bytes = e.finish();
    assert_eq!(v3(&bytes), Ok(()));
    let decoded: Vec<ShadeKey> = ops(&bytes)
        .into_iter()
        .filter(|(op, _)| *op == OP_SHADE_KEYS)
        .flat_map(|(_, p)| {
            assert_eq!(u16_at(&p, 0), 9);
            let n = usize::from(u16_at(&p, 2));
            assert!(n <= SHADE_KEYS_MAX);
            (0..n)
                .map(|i| {
                    let a = 8 + 36 * i;
                    ShadeKey {
                        cx: f32_at(&p, a),
                        cy: f32_at(&p, a + 4),
                        w: f32_at(&p, a + 8),
                        h: f32_at(&p, a + 12),
                        angle: f32_at(&p, a + 16),
                        param: f32_at(&p, a + 20),
                        shape: ShapeKind::from_u8(p[a + 24]).expect("shape"),
                        role: p[a + 25],
                        row: p[a + 26],
                        col: p[a + 27],
                        key_index: u16_at(&p, a + 28),
                        is_util: u16_at(&p, a + 30) == 1,
                        key_color: u32_at(&p, a + 32),
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(decoded, keys);
}

#[test]
fn key_fx_and_popover_round_trip() {
    for style in 0..=4 {
        let fx = key_fx(3, style);
        let mut e = enc();
        e.push();
        e.anim_key(0, 3, style, 0, [0.0; 6], [0.0; 7], [0; 3]);
        assert!(e.key_fx(&fx));
        e.pop();
        let bytes = e.finish();
        assert_eq!(v3(&bytes), Ok(()));
        let (_, p) = ops(&bytes).into_iter().find(|(op, _)| *op == OP_KEY_FX).expect("KEY_FX");
        let back = KeyFx {
            key_index: u16_at(&p, 0),
            press_style: p[2],
            face_only: p[3] & 1 != 0,
            legend_glow: p[3] & 2 != 0,
            scale: (f32_at(&p, 4), f32_at(&p, 8)),
            pressed_text: Some(u32_at(&p, 12)).filter(|&c| c != 0),
            glow_color: u32_at(&p, 16),
            glow_radius: f32_at(&p, 20),
        };
        assert_eq!(back, fx);
    }
    let style = popover(PopoverTarget::Alternates);
    let mut e = enc();
    assert!(e.popover_style(&style));
    let bytes = e.finish();
    let (_, p) = ops(&bytes).into_iter().find(|(op, _)| *op == OP_POPOVER_STYLE).expect("POPOVER_STYLE");
    let back = PopoverStyle {
        target: PopoverTarget::Alternates,
        shape: ShapeKind::from_u8(p[1]).expect("shape"),
        rise_curve: p[2],
        tail_joins_key: p[3] & 1 != 0,
        follow_key_angle: p[3] & 2 != 0,
        param: f32_at(&p, 4),
        fill: u32_at(&p, 8),
        fill_to: u32_at(&p, 12),
        text_color: u32_at(&p, 16),
        highlight_fill: u32_at(&p, 20),
        shadow_color: u32_at(&p, 24),
        shadow_offset: (f32_at(&p, 28), f32_at(&p, 32)),
        shadow_blur: f32_at(&p, 36),
        rise_ms: f32_at(&p, 40),
        shader_id: u16_at(&p, 44),
    };
    assert_eq!(p[0], 1);
    assert_eq!(back, style);
}

#[test]
fn encoder_clamps_to_the_validated_ranges() {
    let mut e = enc();
    e.push();
    e.anim_key(0, 1, 2, 0, [0.0; 6], [0.0; 7], [0; 3]);
    let wild = KeyFx { scale: (0.2, f32::NAN), glow_radius: 99.0, ..key_fx(1, 2) };
    assert!(e.key_fx(&wild));
    e.pop();
    let wild_pop = PopoverStyle { shadow_blur: 80.0, rise_ms: -5.0, param: f32::INFINITY, ..popover(PopoverTarget::LangMenu) };
    assert!(e.popover_style(&wild_pop));
    let wild_key = ShadeKey { w: -3.0, angle: f32::NAN, cx: 1e9, ..shade_key(0) };
    assert!(e.shade_keys(1, &[wild_key]));
    assert_eq!(v3(&e.finish()), Ok(()));
}

#[test]
fn v2_lists_stay_version_two() {
    // no v3 feature: the encoder keeps the lowest version (`MDL1.md` §3.5 rule 1)
    let mut e = enc();
    assert!(e.image_def(3, 8, 8, [0; 32]));
    assert!(e.glyph_run(24.0, 0x1919_19FF, 0, 1, 0, 1, 0, true, 0.0, &[(0x41, 10.0, 10.0)]));
    e.push();
    assert!(e.anim_ambient(6, 4, [0.0; 6]));
    e.pop();
    let bytes = e.finish();
    assert_eq!(u16_at(&bytes, 4), VERSION_V2);
    assert_eq!(validate(&bytes, MAX_BYTES, MAX_OPS).map(|_| ()), Ok(()));
}

#[test]
#[should_panic(expected = "ANIM_KEY particle bits")]
fn particle_bits_cannot_go_into_a_version_three_list() {
    let mut e = enc();
    e.push();
    e.anim_key(0x09, 0, 0, 0, [0.0; 6], [0.0; 7], [0; 3]);
    e.pop();
    e.popover_style(&popover(PopoverTarget::Balloon));
}

#[test]
#[should_panic(expected = "ANIM_TELEMETRY particles")]
fn telemetry_particles_cannot_follow_a_version_three_op() {
    let mut e = enc();
    e.popover_style(&popover(PopoverTarget::Balloon));
    e.anim_telemetry([1, 0, 0, 2], [0, 0], [1.0, 200.0, 0.5]);
}

#[test]
fn unknown_opcode_still_rejects_the_whole_list() {
    for (name, mut bytes) in goldens() {
        // the last op's opcode becomes 0x5F, the first value past the v3 table
        let mut at = HEADER_LEN;
        let mut last = at;
        while at < bytes.len() {
            last = at;
            at += usize::from(u16_at(&bytes, at + 2));
        }
        bytes[last] = 0x5F;
        assert_eq!(v3(&bytes), Err(ValidateError::UnknownOpcode { opcode: 0x5F }), "{name}");
    }
}

#[test]
fn the_shipped_validate_takes_version_three() {
    // `validate()` is what the FFI, the JNI, the reference raster and `compute_damage` call (MDL1.md §3.5 rule 2)
    for (name, bytes) in goldens() {
        assert_eq!(validate(&bytes, MAX_BYTES, MAX_OPS).map(|_| ()), Ok(()), "{name}");
        let mut v5 = bytes.clone();
        v5[4..6].copy_from_slice(&5u16.to_le_bytes());
        assert_eq!(validate(&v5, MAX_BYTES, MAX_OPS).map(|_| ()), Err(ValidateError::UnsupportedVersion(5)), "{name}");
    }
}

/// xorshift64*: the fuzz corpus must be the same on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn verdict(r: Result<(), ValidateError>) -> &'static str {
    match r {
        Ok(()) => "ok",
        Err(ValidateError::BadHeader) => "BadHeader",
        Err(ValidateError::BadMagic) => "BadMagic",
        Err(ValidateError::UnsupportedVersion(_)) => "UnsupportedVersion",
        Err(ValidateError::LengthMismatch) => "LengthMismatch",
        Err(ValidateError::ExceedsHostLimit) => "ExceedsHostLimit",
        Err(ValidateError::BadOpAlignment { .. }) => "BadOpAlignment",
        Err(ValidateError::BadFlags { .. }) => "BadFlags",
        Err(ValidateError::BadPayloadSize { .. }) => "BadPayloadSize",
        Err(ValidateError::InvalidUtf8 { .. }) => "InvalidUtf8",
        Err(ValidateError::StackOverflow) => "StackOverflow",
        Err(ValidateError::StackUnderflow) => "StackUnderflow",
        Err(ValidateError::UnbalancedStack) => "UnbalancedStack",
        Err(ValidateError::ClipDepthOverflow) => "ClipDepthOverflow",
        Err(ValidateError::ScopedOpOutsidePush { .. }) => "ScopedOpOutsidePush",
        Err(ValidateError::DuplicateA11y) => "DuplicateA11y",
        Err(ValidateError::OpCountMismatch { .. }) => "OpCountMismatch",
        Err(ValidateError::UnknownOpcode { .. }) => "UnknownOpcode",
    }
}

/// The ranges of the v3 key-op fields the mutations aim at: `(golden, byte offset in the list)`.
fn targets(bytes: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = HEADER_LEN;
    while at < bytes.len() {
        let size = usize::from(u16_at(bytes, at + 2));
        if matches!(bytes[at], OP_SHADE_KEYS | OP_KEY_FX | OP_POPOVER_STYLE | OP_ANIM_KEY | OP_PUSH | OP_POP) || bytes[at] >= 0x45 {
            out.extend(at..at + size.min(4 + 48));
        }
        at += size;
    }
    out
}

/// Hand-written edge cases on top of the random mutations.
fn edge_cases() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut add = |name: &str, f: &dyn Fn(&mut Encoder)| {
        let mut e = enc();
        f(&mut e);
        out.push((name.to_string(), e.finish()));
    };
    add("edge_popover_twice_same_target", &|e| {
        e.popover_style(&popover(PopoverTarget::Balloon));
        e.popover_style(&popover(PopoverTarget::Balloon));
    });
    add("edge_key_fx_twice_in_a_scope", &|e| {
        e.push();
        e.anim_key(0, 2, 2, 0, [0.0; 6], [0.0; 7], [0; 3]);
        e.key_fx(&key_fx(2, 2));
        e.key_fx(&key_fx(2, 2));
        e.pop();
    });
    add("edge_key_fx_other_key", &|e| {
        e.push();
        e.anim_key(0, 2, 2, 0, [0.0; 6], [0.0; 7], [0; 3]);
        e.key_fx(&key_fx(3, 2));
        e.pop();
    });
    add("edge_key_fx_ffff_without_anim_key", &|e| {
        e.push();
        e.key_fx(&key_fx(0xFFFF, 2));
        e.pop();
    });
    add("edge_three_telemetry", &|e| {
        for _ in 0..3 {
            e.anim_telemetry([1, 0, 0, 0], [0, 0], [1.0, 100.0, 0.0]);
        }
    });
    // The encoder refuses a v3 op after three telemetry ops, so the header goes to 3 by hand: over the v3 cap of 2.
    if let Some((_, b)) = out.last_mut() {
        b[4..6].copy_from_slice(&VERSION_V3.to_le_bytes());
    }
    out
}

fn fuzz_corpus() -> Vec<(String, Vec<u8>, &'static str)> {
    let mut rng = Rng(0x5A5A_C5A0_0000_0001);
    let mut out = Vec::new();
    for (name, bytes) in goldens() {
        out.push((name.to_string(), bytes.clone(), verdict(v3(&bytes))));
        let spots = targets(&bytes);
        // big decks repeat kilobytes per case; a few mutations of them are enough
        let count = if bytes.len() > 1024 { 6 } else { 24 };
        for m in 0..count {
            let mut b = bytes.clone();
            let at = spots[rng.below(spots.len())];
            match rng.below(4) {
                0 => b[at] ^= 1 << rng.below(8),
                1 => b[at] = 0xFF,
                2 => b[at] = 0,
                _ => {
                    // a whole f32 field: NaN or out of range
                    let a = at & !3;
                    let v = if rng.below(2) == 0 { f32::NAN } else { 1.0e6 };
                    if a + 4 <= b.len() && a >= HEADER_LEN {
                        b[a..a + 4].copy_from_slice(&v.to_le_bytes());
                    }
                }
            }
            if b != bytes {
                out.push((format!("{name}_m{m:02}"), b.clone(), verdict(v3(&b))));
            }
        }
    }
    for (name, b) in edge_cases() {
        let v = verdict(v3(&b));
        out.push((name, b, v));
    }
    out
}

#[test]
fn edge_cases_are_rejected() {
    for (name, b) in edge_cases() {
        let r = v3(&b);
        assert!(r.is_err(), "{name} validated");
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        write!(s, "{b:02x}").expect("String write");
        s
    })
}

fn fnv(bytes: &[u8]) -> String {
    let h = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("0x{h:016x}")
}

/// Every committed file of the corpus, `(path under Tests/mdl1-v3-keys, bytes)`.
fn corpus_files() -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut index = String::from("{\n  \"note\": \"C5a goldens (MDL1 v3 key ops), from the Core encoder. Core's reference raster skips them (draws none).\",\n  \"goldens\": [\n");
    let gs = goldens();
    for (i, (name, bytes)) in gs.iter().enumerate() {
        files.push((format!("golden/{name}.mdl1"), bytes.clone()));
        let sep = if i + 1 == gs.len() { "" } else { "," };
        writeln!(index, "    {{ \"name\": \"{name}\", \"bytes\": {}, \"fnv1a64\": \"{}\" }}{sep}", bytes.len(), fnv(bytes)).expect("write");
    }
    index.push_str("  ]\n}\n");
    files.push(("index.json".into(), index.into_bytes()));

    let fuzz = fuzz_corpus();
    let mut json = String::from("[\n");
    let mut swift = String::from(
        "// Generated by Meowpuut-Core `cargo test -p meowpuut-script --test mdl1_v3_keys` (MEW_BLESS=1). Do not edit.\n\
         // MDL1 v3 key-op corpus (C5a): each list and Core's verdict at max version 3 (\"ok\" or the ValidateError name).\n\n\
         enum Mdl1V3KeysCorpus {\n    static let cases: [(name: String, hex: String, verdict: String)] = [\n",
    );
    let mut kotlin = String::from(
        "// Generated by Meowpuut-Core `cargo test -p meowpuut-script --test mdl1_v3_keys` (MEW_BLESS=1). Do not edit.\n\
         // MDL1 v3 key-op corpus (C5a): each list and Core's verdict at max version 3 (\"ok\" or the ValidateError name).\n\n\
         object Mdl1V3KeysCorpus {\n    data class Case(val name: String, val hex: String, val verdict: String)\n\n    val cases: List<Case> = listOf(\n",
    );
    for (i, (name, b, v)) in fuzz.iter().enumerate() {
        let h = hex(b);
        let sep = if i + 1 == fuzz.len() { "" } else { "," };
        writeln!(json, "  {{ \"name\": \"{name}\", \"verdict\": \"{v}\", \"hex\": \"{h}\" }}{sep}").expect("write");
        writeln!(swift, "        (name: \"{name}\", hex: \"{h}\", verdict: \"{v}\"),").expect("write");
        writeln!(kotlin, "        Case(\"{name}\", \"{h}\", \"{v}\"){sep}").expect("write");
    }
    json.push_str("]\n");
    swift.push_str("    ]\n}\n");
    kotlin.push_str("    )\n}\n");
    files.push(("fuzz.json".into(), json.into_bytes()));
    files.push(("swift/Mdl1V3KeysCorpus.swift".into(), swift.into_bytes()));
    files.push(("kotlin/Mdl1V3KeysCorpus.kt".into(), kotlin.into_bytes()));
    files
}

#[test]
fn committed_corpus_equals_a_fresh_generation() {
    let root = corpus_dir();
    let bless = std::env::var_os("MEW_BLESS").is_some();
    let mut stale = Vec::new();
    for (rel, bytes) in corpus_files() {
        let path = root.join(&rel);
        if std::fs::read(&path).ok().as_deref() == Some(bytes.as_slice()) {
            continue;
        }
        if bless {
            std::fs::create_dir_all(path.parent().expect("corpus paths have a parent")).expect("mkdir");
            std::fs::write(&path, &bytes).expect("write");
        } else {
            stale.push(rel);
        }
    }
    assert!(stale.is_empty(), "differs from a fresh generation (MEW_BLESS=1 rewrites): {stale:?}");
}

#[test]
fn fuzz_corpus_is_mixed_and_never_panics() {
    let fuzz = fuzz_corpus();
    let ok = fuzz.iter().filter(|(_, _, v)| *v == "ok").count();
    assert!(ok >= goldens().len() && ok < fuzz.len(), "{ok} of {} accepted", fuzz.len());
    // every list also walks the v2 validator without a panic
    for (_, b, _) in &fuzz {
        let _ = validate(b, MAX_BYTES, MAX_OPS);
    }
}
