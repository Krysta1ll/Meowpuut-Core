//! G-7 (richer `sfx.synth`) acceptance tests (CANVAS-LIMITS.md G-7): seed table, legacy identity,
//! SVF filters, noise layer, tag 2 encoding, `sfx.synthSeed`, the 24 per second rate.

use meowpuut_script::check::analyze;
use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::fx::{FX_SEED_STATES, FX_LFSR_SEED};
use meowpuut_script::mbc::host_abi::entries_for_cap;
use meowpuut_script::mbc::{
    compile, decode, decode_sfx_cmd, encode, pcm_hash_fnv1a64, synthesize_pcm, synthesize_pcm_seeded, FxEntry,
    Policy, SfxCmd, SynthFilter, SynthPatch, SynthWave, Vm, VmEvent,
};
use meowpuut_script::{check, parse, route};

fn policy() -> Policy {
    Policy {
        host: HostId::KeyboardCanvas,
        granted: CapSet::of(&[Cap::Device, Cap::Draw, Cap::Kit, Cap::Pads, Cap::Time, Cap::Sfx]),
    }
}

fn compile_src(src: &str) -> Vec<u8> {
    let mut sink = Sink::new();
    let routing = route::classify(src, &mut sink).expect("route");
    let file = parse::parse_file(src, &routing, &mut sink).expect("parse");
    let checked = analyze(&file, src, HostId::KeyboardCanvas, &mut sink);
    assert!(checked.is_some() && !sink.has_errors(), "{:?}", sink.finish().0);
    let checked = checked.unwrap();
    compile(&checked, &policy()).expect("compile")
}

fn program(patch: &str, call: &str) -> String {
    format!(
        "@meow 8.0 for keyboard.canvas\ncart {{ needs: draw kit pads sfx\n  rate: 30 }}\nlet p = {patch}\non press(x) {{ {call} }}\nview {{ draw.clear(kit.ink) }}\n"
    )
}

fn press_sfx(src: &str) -> Vec<SfxCmd> {
    let bytes = compile_src(src);
    let mut vm = Vm::new(&bytes, &policy(), 1).expect("vm");
    vm.step(VmEvent::Start).unwrap();
    let r = vm.step(VmEvent::Press { pad: 0, touch_id: 0, x: 1.0, y: 1.0 }).unwrap();
    r.sfx[..usize::from(r.sfx_len)].iter().map(|&w| decode_sfx_cmd(w).expect("kind 2")).collect()
}

/// One Galois LFSR step, restated here so the seed table is checked against the polynomial
/// rather than against the code under test.
fn step(s: u16) -> u16 {
    let lsb = s & 1;
    (s >> 1) ^ if lsb == 1 { 0xB400 } else { 0 }
}

#[test]
fn seed_table_is_locked_and_spread() {
    assert_eq!(FX_SEED_STATES[0], FX_LFSR_SEED);
    assert_eq!(
        FX_SEED_STATES,
        [
            0xACE1, 0xB6B4, 0xB9BC, 0x666C, 0x10AB, 0x9141, 0x9B29, 0x6488, 0x5F32, 0x535F, 0x565B, 0x6ED0, 0x53C8,
            0x4820, 0xF3E8, 0xD29E
        ]
    );
    // Phase of every state along the one 65 535-step cycle, then the shortest cyclic distance.
    let mut phase = vec![u32::MAX; 65_536];
    let mut s = FX_LFSR_SEED;
    for i in 0..65_535u32 {
        phase[usize::from(s)] = i;
        s = step(s);
    }
    assert_eq!(s, FX_LFSR_SEED, "the polynomial is maximal length");
    let p: Vec<u32> = FX_SEED_STATES.iter().map(|&s| phase[usize::from(s)]).collect();
    let mut min = u32::MAX;
    for i in 0..16 {
        for j in i + 1..16 {
            let d = p[i].abs_diff(p[j]);
            min = min.min(d.min(65_535 - d));
        }
    }
    assert!(min >= 4000, "closest pair of seeds is {min} steps apart");
}

fn noisy() -> SynthPatch {
    SynthPatch { wave: SynthWave::Noise, attack: 0.0, decay: 0.0, hold: 0.05, release: 0.0, sustain: 1.0, gain: 1.0, ..SynthPatch::default() }
}

#[test]
fn seeds_pick_a_sound_only_where_there_is_noise() {
    let n = noisy();
    assert_eq!(synthesize_pcm(&n, 0), synthesize_pcm_seeded(&n, 0, 0), "seed 0 is the old sound");
    let hashes: Vec<u64> = (0..16).map(|s| pcm_hash_fnv1a64(&synthesize_pcm_seeded(&n, 0, s))).collect();
    let mut uniq = hashes.clone();
    uniq.sort_unstable();
    uniq.dedup();
    assert_eq!(uniq.len(), 16, "16 seeds, 16 sounds");
    assert_eq!(hashes[3], pcm_hash_fnv1a64(&synthesize_pcm_seeded(&n, 0, 3)), "same seed, same bytes");

    let tone = SynthPatch::default();
    assert_eq!(synthesize_pcm_seeded(&tone, 0, 0), synthesize_pcm_seeded(&tone, 0, 9), "no noise source ignores the seed");
    let layered = SynthPatch { noise: 0.5, ..tone };
    assert_ne!(synthesize_pcm_seeded(&layered, 0, 0), synthesize_pcm_seeded(&layered, 0, 9));
}

#[test]
fn tag2_without_active_fields_sounds_like_tag0() {
    // q = 0 and noise = 0: the new fields only parameterise layers that are off.
    let legacy = SynthPatch { wave: SynthWave::Saw, decay: 0.05, hold: 0.02, ..SynthPatch::default() };
    let v2 = SynthPatch { noise_center: 900.0, noise_q: 4.0, noise_decay: 0.3, ..legacy };
    assert!(v2.uses_v2() && !legacy.uses_v2());
    for seed in [0, 5, 15] {
        assert_eq!(synthesize_pcm_seeded(&legacy, 2, seed), synthesize_pcm_seeded(&v2, 2, seed));
    }
}

fn rms(pcm: &[i16]) -> f64 {
    (pcm.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt()
}

#[test]
fn svf_band_and_high_are_bounded_and_shaped() {
    let sine = |f: f64, filter, q| SynthPatch {
        freq: f,
        to: f,
        attack: 0.0,
        decay: 0.0,
        hold: 0.1,
        release: 0.0,
        sustain: 1.0,
        gain: 0.1,
        cutoff: 1000.0,
        filter,
        q,
        ..SynthPatch::default()
    };
    let level = |p: SynthPatch| rms(&synthesize_pcm(&p, 0)[2400..]);
    // Band-pass: the centre passes, far-off tones do not.
    let (at, lo, hi) = (level(sine(1000.0, SynthFilter::Band, 4.0)), level(sine(100.0, SynthFilter::Band, 4.0)), level(sine(8000.0, SynthFilter::Band, 4.0)));
    assert!(at > 8.0 * lo && at > 8.0 * hi, "band {at} vs {lo} / {hi}");
    // High-pass: a high tone passes, a low one is cut.
    let (pass, cut) = (level(sine(8000.0, SynthFilter::High, 0.7)), level(sine(100.0, SynthFilter::High, 0.7)));
    assert!(pass > 20.0 * cut, "high {pass} vs {cut}");
    // Low-pass resonance peaks at the cutoff.
    assert!(level(sine(1000.0, SynthFilter::Low, 8.0)) > 3.0 * level(sine(1000.0, SynthFilter::Low, 0.5)));
    // Full-scale noise through the most resonant filters stays inside i16 and still sounds.
    for filter in [SynthFilter::Low, SynthFilter::Band, SynthFilter::High] {
        let p = SynthPatch { filter, q: 12.0, cutoff: 3000.0, noise: 1.0, noise_q: 12.0, ..noisy() };
        assert!(p.validate().is_ok());
        let pcm = synthesize_pcm(&p, 0);
        assert!(pcm.iter().any(|&s| s != 0));
    }
}

#[test]
fn noise_layer_decays_from_the_attack() {
    let p = SynthPatch { attack: 0.0, decay: 0.0, hold: 0.3, release: 0.0, sustain: 0.0, gain: 1.0, cutoff: 12_000.0, noise: 1.0, noise_decay: 0.02, noise_center: 4000.0, ..SynthPatch::default() };
    // sustain 0 silences the main layer; only the noise layer, which ignores the ADSR, is heard.
    let pcm = synthesize_pcm(&p, 0);
    let (head, tail) = (rms(&pcm[..2400]), rms(&pcm[pcm.len() - 2400..]));
    assert!(head > 1.5 * tail, "noise layer fades: {head} vs {tail}");
}

#[test]
fn tag0_bytes_stay_and_tag2_round_trips() {
    let legacy = program("{ wave: \"square\", freq: 440 }", "sfx.synth(p)");
    let bytes = compile_src(&legacy);
    let m = decode(&bytes).unwrap();
    assert_eq!(m.ext.fx_table[0].tag(), 0);
    // Tag 0 record: 4 header bytes + 11 f64.
    let freq = bytes.windows(8).position(|w| w == 440.0f64.to_le_bytes()).expect("freq");
    assert_eq!(&bytes[freq - 4..freq], &[0, 2, 0, 0], "tag 0, square, zero pad");

    let rich = program(
        "{ wave: \"noise\", filter: \"band\", q: 3, noise: 0.4, noiseBand: vec2(2500, 2), noiseDecay: 0.1 }",
        "sfx.synthSeed(p, 7)",
    );
    let bytes = compile_src(&rich);
    let m = decode(&bytes).unwrap();
    let FxEntry::Synth(p) = &m.ext.fx_table[0] else { panic!("synth") };
    assert_eq!(m.ext.fx_table[0].tag(), 2);
    assert_eq!((p.filter, p.q, p.noise, p.noise_center, p.noise_q, p.noise_decay), (SynthFilter::Band, 3.0, 0.4, 2500.0, 2.0, 0.1));
    assert_eq!(encode(&m), bytes, "decode then encode is the identity");
    let freq = bytes.windows(8).position(|w| w == 440.0f64.to_le_bytes()).expect("freq");
    assert_eq!(&bytes[freq - 4..freq], &[2, 4, 1, 0], "tag 2, noise, band, zero pad");
}

#[test]
fn filter_needs_q_and_ranges_are_checked() {
    let codes = |patch: &str| {
        check(&program(patch, "sfx.synth(p)"), None).diagnostics.into_iter().map(|d| d.code).collect::<Vec<_>>()
    };
    assert!(codes("{ filter: \"band\" }").contains(&Code::ETyp005), "band without q");
    assert!(codes("{ filter: \"high\", q: 0.2 }").contains(&Code::ETyp005));
    assert!(codes("{ q: 13 }").contains(&Code::ETyp005));
    assert!(codes("{ noise: 1.5 }").contains(&Code::ETyp005));
    assert!(codes("{ noise: 0.5, noiseDecay: 0.0005 }").contains(&Code::ETyp005));
    assert!(!codes("{ filter: \"band\", q: 0.5 }").contains(&Code::ETyp005));
}

#[test]
fn synth_seed_reaches_the_sfx_word_and_is_canonical() {
    let noise = program("{ wave: \"noise\" }", "sfx.synthSeed(p, 9, {pitch: 2, gain: 1})");
    assert_eq!(press_sfx(&noise), vec![SfxCmd::Synth { fx_index: 0, pitch: 2, gain: 15, seed: 9 }]);
    // A seed above 15 clamps; a patch with no noise source sends seed 0.
    let big = program("{ wave: \"noise\" }", "sfx.synthSeed(p, 99)");
    assert!(matches!(press_sfx(&big)[..], [SfxCmd::Synth { seed: 15, .. }]));
    let tone = program("{ wave: \"sine\" }", "sfx.synthSeed(p, 9)");
    assert!(matches!(press_sfx(&tone)[..], [SfxCmd::Synth { seed: 0, .. }]));
    // Plain sfx.synth keeps its 3-register encoding and plays seed 0.
    let plain = program("{ wave: \"noise\" }", "sfx.synth(p)");
    assert!(matches!(press_sfx(&plain)[..], [SfxCmd::Synth { seed: 0, .. }]));
}

#[test]
fn synth_rate_is_24_a_second() {
    let src = program("{ wave: \"noise\" }", "for i in 0..8 { sfx.synthSeed(p, i) }")
        .replace("on press(x)", "on tick");
    let bytes = compile_src(&src);
    let mut vm = Vm::new(&bytes, &policy(), 1).unwrap();
    vm.step(VmEvent::Start).unwrap();
    // Ticks 1..=29 share one rate second: 3 steps of 8 calls pass, the 4th is cut.
    let n: Vec<u8> = (0..4).map(|_| vm.step(VmEvent::Tick).unwrap().sfx_len).collect();
    assert_eq!(n, vec![8, 8, 8, 0]);
}

#[test]
fn new_host_fns_sit_after_the_shipped_ids() {
    let sfx: Vec<(String, u16)> = entries_for_cap(Cap::Sfx)
        .iter()
        .map(|e| match e.target {
            meowpuut_script::mbc::host_abi::HostTarget::Fn(h) => (h.display(), e.fn_id),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        sfx,
        vec![("sfx.note".into(), 0), ("sfx.play".into(), 1), ("sfx.synth".into(), 2), ("sfx.synthSeed".into(), 3)]
    );
}
