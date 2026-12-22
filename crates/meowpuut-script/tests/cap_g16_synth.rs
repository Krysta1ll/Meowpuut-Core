//! G-16 (`sfx.synth` deterministic synthesis) acceptance tests (`T-33`,
//! `CANVAS.md` §9.2–§9.4) and G-20 hard-invariant negative guards.

use meowpuut_script::diag::{Code, Sink};
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::format::{
    abc, abx, ext, Block, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG,
};
use meowpuut_script::mbc::{
    compile, decode, decode_sfx_cmd, encode, pcm_hash_fnv1a64, synthesize_pcm, verify, ExtTable,
    FxEntry, FxMixer, MbcError, Policy, SfxCmd, SynthPatch, SynthWave, Vm, VmEvent,
    FX_PEAK_LIMIT_I16, FX_SAMPLE_RATE,
};
use meowpuut_script::{check, parse, Severity};

const CANVAS_CAPS: CapSet = CapSet::of(&[
    Cap::Kit,
    Cap::Device,
    Cap::Draw,
    Cap::Cats,
    Cap::Time,
    Cap::Rand,
    Cap::Clock,
    Cap::Date,
    Cap::Pads,
    Cap::Touch,
    Cap::Save,
    Cap::Sfx,
    Cap::Haptic,
]);

/// sine, triangle, square, saw, noise.
const GOLDEN_PCM_HASHES: [u64; 5] = [
    0xdd80_11f0_022a_b167,
    0xa349_02e6_f777_6e20,
    0xb962_8f85_e9f8_c5b8,
    0x1811_46f9_b2f4_233c,
    0x2108_764f_c69f_64d7,
];

fn canvas_policy() -> Policy {
    Policy { host: HostId::KeyboardCanvas, granted: CANVAS_CAPS }
}

fn check_codes(src: &str, host: HostId) -> Vec<Code> {
    let parsed = parse(src);
    let mut diags = parsed.report.diagnostics;
    if let Some(file) = &parsed.file {
        let mut sink = Sink::new();
        let _ = check::analyze(file, src, host, &mut sink);
        diags.extend(sink.finish().0);
    }
    diags.into_iter().filter(|d| d.severity() == Severity::Error).map(|d| d.code).collect()
}

fn compile_canvas(src: &str) -> Vec<u8> {
    let parsed = parse(src);
    let file = parsed.file.as_ref().expect("parsed AST");
    let mut sink = Sink::new();
    let checked = check::analyze(file, src, HostId::KeyboardCanvas, &mut sink);
    let (diags, _) = sink.finish();
    let checked = checked.unwrap_or_else(|| panic!("expected clean check, got: {diags:?}"));
    compile(&checked, &canvas_policy()).expect("compile succeeds")
}

fn verify_code(bytes: &[u8], policy: &Policy) -> Option<&'static str> {
    verify(bytes, policy).err().map(MbcError::code)
}

#[test]
fn g16_frontend_const_ranges_and_fx_table_limits() {
    // Valid full + default-omitted patches compile and deduplicate into fx_table.
    let ok_src = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit pads sfx }
let blip = {
  wave: "square", freq: 660, to: 990,
  attack: 0.005, decay: 0.08, sustain: 0.3, hold: 0.05, release: 0.12,
  gain: 0.8, cutoff: 6000, vibrato: vec2(0.5, 6)
}
let minimal = { wave: "triangle", freq: 520 }
on press(p) {
  sfx.synth(blip, {pitch: 3, gain: 0.75})
  sfx.synth(blip, {pitch: -5, gain: 1})
  sfx.synth(minimal)
}
view { draw.clear(kit.deck) }
"#;
    let bytes = compile_canvas(ok_src);
    let module = decode(&bytes).expect("decode MBC1 with ext_table");
    assert_eq!(module.ext.fx_table.len(), 2, "reused `blip` deduplicates to 1 slot");
    match &module.ext.fx_table[1] {
        FxEntry::Synth(p) => {
            assert_eq!(p.wave, SynthWave::Triangle);
            assert_eq!(p.freq, 520.0);
            assert_eq!(p.to, 520.0, "omitted `to` defaults to `freq`");
            assert_eq!(p.cutoff, 12_000.0);
        }
        other => panic!("expected Synth entry, got {other:?}"),
    }

    // Non-const patch (depends on local/event parameter) -> E-EFF-004.
    let non_const = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit pads sfx }
on press(p) {
  sfx.synth({ wave: "sine", freq: 440 + p.index * 10 })
}
view { draw.clear(kit.deck) }
"#;
    assert!(check_codes(non_const, HostId::KeyboardCanvas).contains(&Code::EEff004));

    // Out-of-range frequency -> E-TYP-005.
    let bad_freq = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit sfx }
on tick { sfx.synth({ wave: "sine", freq: 20 }) }
view { draw.clear(kit.deck) }
"#;
    assert!(check_codes(bad_freq, HostId::KeyboardCanvas).contains(&Code::ETyp005));

    // Envelope sum > 2 s -> E-TYP-005.
    let bad_dur = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit sfx }
on tick { sfx.synth({ attack: 0.6, decay: 0.6, hold: 0.5, release: 0.5 }) }
view { draw.clear(kit.deck) }
"#;
    assert!(check_codes(bad_dur, HostId::KeyboardCanvas).contains(&Code::ETyp005));

    // Unknown field -> E-TYP-011.
    let bad_field = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit sfx }
on tick { sfx.synth({ wave: "sine", bogus: 1 }) }
view { draw.clear(kit.deck) }
"#;
    assert!(check_codes(bad_field, HostId::KeyboardCanvas).contains(&Code::ETyp011));

    // sfx.synth in view -> E-EFF-001 (acts forbidden in view).
    let in_view = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit sfx }
view {
  draw.clear(kit.deck)
  sfx.synth({ wave: "sine" })
}
"#;
    assert!(check_codes(in_view, HostId::KeyboardCanvas).contains(&Code::EEff001));

    // > 64 distinct patches -> E-LIM-004; 64 distinct patches passes.
    let make_many = |n: usize| -> String {
        let mut s = String::from("@meow 8.0 for keyboard.canvas\ncart { needs: draw kit sfx }\non tick {\n");
        for i in 0..n {
            s.push_str(&format!("  sfx.synth({{ freq: {} }})\n", 100 + i * 10));
        }
        s.push_str("}\nview { draw.clear(kit.deck) }\n");
        s
    };
    assert!(check_codes(&make_many(64), HostId::KeyboardCanvas).is_empty());
    assert!(check_codes(&make_many(65), HostId::KeyboardCanvas).contains(&Code::ELim004));
}

#[test]
fn g16_vm_u32_encoding_and_24_per_sec_rate_cap() {
    let src = r#"@meow 8.0 for keyboard.canvas
cart {
  needs: draw kit pads sfx
  rate: 30
}
let p0 = { wave: "square", freq: 440, attack: 0.005, decay: 0.05, sustain: 0.4, release: 0.05 }
on press(p) {
  sfx.synth(p0, {pitch: -30, gain: 0.5})
  sfx.synth(p0, {pitch: 12, gain: 1})
}
on tick {
  for i in 0..10 {
    sfx.synth(p0, {pitch: i, gain: 0.8})
  }
}
view { draw.clear(kit.deck) }
"#;
    let bytes = compile_canvas(src);
    let mut vm = Vm::new(&bytes, &canvas_policy(), 7).expect("vm new");

    // Press emits kind=2 u32 commands with clamped pitch (-24..=24) and quantized gain.
    let res = vm.step(VmEvent::Press { pad: 0, touch_id: 0, x: 10.0, y: 10.0 }).expect("press");
    assert_eq!(res.sfx_len, 2);
    assert_eq!(
        decode_sfx_cmd(res.sfx[0]),
        Some(SfxCmd::Synth { fx_index: 0, pitch: -24, gain: 8, seed: 0 })
    );
    assert_eq!(
        decode_sfx_cmd(res.sfx[1]),
        Some(SfxCmd::Synth { fx_index: 0, pitch: 12, gain: 15, seed: 0 })
    );

    // 24 synth calls a second, at most 8 staged per step: 2 from the press, then 8 + 8 + 6.
    for want in [8, 8, 6, 0] {
        let r = vm.step(VmEvent::Tick).expect("tick");
        assert_eq!(r.sfx_len, want);
    }

    // Advance past 30 ticks (rate = 30 Hz -> next second bucket): budget resets (24/s, 8 per step).
    let mut reset_len = 0;
    for _ in 0..30 {
        let r = vm.step(VmEvent::Tick).expect("tick advance");
        if r.sfx_len > 0 {
            reset_len = r.sfx_len;
            break;
        }
    }
    assert_eq!(reset_len, 8, "rate bucket resets on next second");
}

#[test]
fn g16_deterministic_pcm_synthesis_and_dsp_properties() {
    let waves = [
        SynthWave::Sine,
        SynthWave::Triangle,
        SynthWave::Square,
        SynthWave::Saw,
        SynthWave::Noise,
    ];
    let mut hashes = Vec::new();
    for wave in waves {
        let patch = SynthPatch {
            wave,
            freq: 440.0,
            to: 880.0,
            attack: 0.01,
            decay: 0.04,
            sustain: 0.6,
            hold: 0.03,
            release: 0.02,
            gain: 0.85,
            cutoff: 6000.0,
            vibrato_depth: 0.4,
            vibrato_rate: 5.0,
        ..SynthPatch::default()
        };
        let pcm_a = synthesize_pcm(&patch, 3);
        let pcm_b = synthesize_pcm(&patch, 3);
        assert_eq!(pcm_a.len(), (0.10 * FX_SAMPLE_RATE as f64) as usize);
        assert_eq!(pcm_a, pcm_b, "synthesis must be 100% deterministic for {wave:?}");
        assert!(pcm_a.iter().any(|&s| s.abs() > 1000), "non-silent output for {wave:?}");
        hashes.push(pcm_hash_fnv1a64(&pcm_a));
    }
    // Golden FNV-1a hashes: every end (arm64, x86_64, wasm32) must match these (T-33).
    assert_eq!(hashes, GOLDEN_PCM_HASHES, "PCM drifted: {hashes:#018x?}");

    // Low-pass filter reduces high-frequency slew on LFSR noise.
    let bright = SynthPatch { wave: SynthWave::Noise, cutoff: 12_000.0, attack: 0.0, decay: 0.0, hold: 0.05, release: 0.0, sustain: 1.0, gain: 1.0, ..SynthPatch::default() };
    let dark = SynthPatch { cutoff: 250.0, ..bright };
    let slew = |pcm: &[i16]| -> u64 {
        pcm.windows(2).map(|w| (i32::from(w[1]) - i32::from(w[0])).unsigned_abs() as u64).sum()
    };
    assert!(slew(&synthesize_pcm(&dark, 0)) * 3 < slew(&synthesize_pcm(&bright, 0)));

    // Exponential frequency glide from 200 Hz -> 1600 Hz increases zero-crossing rate.
    let glide = SynthPatch {
        wave: SynthWave::Sine,
        freq: 200.0,
        to: 1600.0,
        attack: 0.0,
        decay: 0.0,
        hold: 0.1,
        release: 0.0,
        sustain: 1.0,
        gain: 1.0,
        cutoff: 12_000.0,
        vibrato_depth: 0.0,
        vibrato_rate: 0.0,
        ..SynthPatch::default()
    };
    let pcm = synthesize_pcm(&glide, 0);
    let zc = |seg: &[i16]| seg.windows(2).filter(|w| (w[0] < 0) != (w[1] < 0)).count();
    assert!(zc(&pcm[pcm.len() / 2..]) > zc(&pcm[..pcm.len() / 2]) * 2);
}

#[test]
fn g16_t33_mixer_voice_steal_minus12_dbfs_and_silent_mute() {
    let sq = SynthPatch {
        wave: SynthWave::Square,
        freq: 440.0,
        to: 440.0,
        attack: 0.0,
        decay: 0.0,
        hold: 0.05,
        release: 0.0,
        sustain: 1.0,
        gain: 1.0,
        cutoff: 12_000.0,
        vibrato_depth: 0.0,
        vibrato_rate: 0.0,
        ..SynthPatch::default()
    };
    let pcm = synthesize_pcm(&sq, 0);

    // 1. 9th voice steals the oldest (id 1); voices 2..=9 remain active.
    let mut mixer = FxMixer::new();
    let mut stolen = Vec::new();
    for id in 1..=9 {
        mixer.start(id, pcm.clone(), 1.0, |e| stolen.push(e));
    }
    assert_eq!(stolen, [1]);
    assert_eq!(mixer.active_voices(), 8);
    assert!(mixer.active_voice_ids().eq(2..=9));

    // 2. 8-voice full-scale square-wave stress test: peak <= -12 dBFS (<= 8230); all end with the buffer.
    let mut buf = vec![0i16; pcm.len()];
    let mut ended = Vec::new();
    mixer.mix(&mut buf, 1.0, |e| ended.push(e));
    let peak = buf.iter().map(|&s| s.unsigned_abs()).max().unwrap_or(0);
    assert!(peak > 4000, "mixer should produce audible signal, got peak={peak}");
    assert!(
        peak <= FX_PEAK_LIMIT_I16 as u16,
        "8-voice square-wave peak {peak} exceeded -12 dBFS ceiling ({FX_PEAK_LIMIT_I16})"
    );
    assert!(ended.into_iter().eq(2..=9));

    // 3. Silent switch / mute (host volume 0) forces exact all-zero silence even under 8 full-scale voices.
    let mut muted_mixer = FxMixer::new();
    for id in 0..8 {
        muted_mixer.start(id, pcm.clone(), 1.0, |_| {});
    }
    let mut muted_buf = vec![123i16; 512];
    muted_mixer.mix(&mut muted_buf, 0.0, |_| {});
    assert!(muted_buf.iter().all(|&s| s == 0), "silent switch must mute all output");
}

#[test]
fn g20_hard_invariants_sfx_synth_guards() {
    // Invariant 1: typing_signals host (keyboard.theme) MUST reject sfx.synth (Cap::Sfx denied).
    let on_theme = r#"@meow 8.0 for keyboard.theme
view backdrop {
  draw.clear(kit.deck)
}
fn bad() {
  sfx.synth({ wave: "sine" })
}
"#;
    let codes = check_codes(on_theme, HostId::KeyboardTheme);
    assert!(codes.contains(&Code::ECap001), "keyboard.theme must deny Cap::Sfx, got {codes:?}");

    // Verifier rule 8: HOST(sfx.synth) without Cap::Sfx -> E-MBC-024; with it, the
    // index register must be a `LOADI` of a `Synth` entry -> E-MBC-028.
    let host_idx = HostId::ALL.iter().position(|&h| h == HostId::KeyboardCanvas).unwrap() as u16;
    let m = Module {
        lang: LANG,
        cost: COST_TABLE,
        host: host_idx,
        caps: 0,
        state_slots: 0,
        save_slots: 0,
        max_stack: 3,
        max_depth: 1,
        consts: vec![],
        funcs: vec![Func { start: 0, len: 6, regs: 3, params: 0, rets: 0 }],
        entries: vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }],
        code: vec![
            abx(Op::LoadI, 0, 0),
            abx(Op::LoadI, 1, 0),
            abx(Op::LoadI, 2, 1),
            abc(Op::Host, 0, Cap::Sfx as u8, 3),
            ext(2, 0),
            abc(Op::Ret, 0, 0, 0),
        ],
        blocks: vec![Block { start: 0, fuel: 8 }],
        ext: ExtTable::default(),
        save_meta: None,
    };
    let no_sfx = Policy { host: HostId::KeyboardCanvas, granted: CANVAS_CAPS.minus(CapSet::of(&[Cap::Sfx])) };
    assert_eq!(verify_code(&encode(&m), &no_sfx), Some("E-MBC-024"));
    assert_eq!(verify_code(&encode(&m), &canvas_policy()), Some("E-MBC-028"));

    // Tampered ext_table with out-of-range frequency (99_000 Hz) -> E-MBC-028.
    let mut bad_m = m;
    bad_m.ext.fx_table.push(FxEntry::Synth(SynthPatch { freq: 99_000.0, ..SynthPatch::default() }));
    assert_eq!(verify_code(&encode(&bad_m), &canvas_policy()), Some("E-MBC-028"));
}
