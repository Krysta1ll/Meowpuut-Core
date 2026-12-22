//! `sfx.synth` patch constants (stored by [`super::ext`]), `sfx[]` `u32` command codec, 48 kHz mono `i16` procedural PCM
//! synthesis (`mpl_fx_pcm`), and Core's one 8-voice −12 dBFS mixer (`mpl_vm_mixer_*` wraps it)
//! (`CANVAS.md` §9.2–§9.3, `LANGUAGE.md` §16.3 & §16.5).
//!
//! All transcendental math goes through [`crate::fold::math`] (msun/fdlibm) so
//! PCM output is bit-identical across arm64, x86_64, and wasm32.

use crate::fold::math;

/// Fixed synthesis sample rate in Hz (`CANVAS.md` §9.2).
pub const FX_SAMPLE_RATE: u32 = 48_000;
/// Maximum total ADSR envelope duration in seconds (`CANVAS.md` §9.2).
pub const FX_MAX_DURATION_SEC: f64 = 2.0;
/// Maximum synthesized samples per voice (`2.0 s * 48 kHz`).
pub const FX_MAX_SAMPLES: usize = 96_000;
/// Maximum simultaneous voices in the mixer (`CANVAS.md` §9.3).
pub const FX_MAX_VOICES: usize = 8;
/// Peak output ceiling: −12 dBFS (`10^(-12/20) ≈ 0.251188643150958`).
pub const FX_PEAK_LIMIT_LINEAR: f64 = 0.251_188_643_150_958;
/// Maximum `i16` magnitude at −12 dBFS (`floor(32767 * 10^(-12/20))`).
pub const FX_PEAK_LIMIT_I16: i16 = 8230;
/// Fixed seed for the 16-bit maximal-length Galois LFSR noise generator.
pub const FX_LFSR_SEED: u16 = 0xACE1;
/// Feedback polynomial for 16-bit Galois LFSR (`x^16 + x^14 + x^13 + x^11 + 1`).
const FX_LFSR_POLY: u16 = 0xB400;
/// Largest per-call `sfx.synth` seed (`CANVAS-LIMITS.md` G-7); 4 bits in the `sfx[]` word.
pub const FX_MAX_SEED: u8 = 15;

/// `n` steps of the Galois LFSR from `state` (one step is the `lfsr_next` transition).
const fn lfsr_advance(mut state: u16, n: u32) -> u16 {
    let mut i = 0;
    while i < n {
        let bit = state & 1;
        state >>= 1;
        if bit != 0 {
            state ^= FX_LFSR_POLY;
        }
        i += 1;
    }
    state
}

/// Steps between neighbouring seed slots. The LFSR is one 65 535-step cycle, so a seed is only a
/// phase; spacing the 16 slots evenly keeps every pair at least 4 095 samples apart.
const FX_SEED_STRIDE: u32 = 4096;
/// The noise layer's LFSR starts this many steps after the main one (half a seed slot), so the
/// two layers never replay the same white sequence.
const FX_NOISE_LAYER_OFFSET: u32 = 2048;

/// LFSR start state of per-call `seed` `k` (`0..=15`): `0xACE1` advanced `k * 4096` steps, so
/// seed 0 is today's sound.
pub const FX_SEED_STATES: [u16; 16] = {
    let mut t = [0u16; 16];
    let mut k = 0;
    while k < 16 {
        t[k] = lfsr_advance(FX_LFSR_SEED, k as u32 * FX_SEED_STRIDE);
        k += 1;
    }
    t
};

/// Advances `lfsr` one step and returns the new state as a sample in `[-1, 1]`.
fn lfsr_next(lfsr: &mut u16) -> f64 {
    let bit = *lfsr & 1;
    *lfsr >>= 1;
    if bit != 0 {
        *lfsr ^= FX_LFSR_POLY;
    }
    (f64::from(*lfsr) - 32_767.5) / 32_767.5
}

/// Oscillator waveform (`CANVAS.md` §9.2).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum SynthWave {
    Sine = 0,
    Triangle = 1,
    Square = 2,
    Saw = 3,
    Noise = 4,
}

impl SynthWave {
    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Sine),
            1 => Some(Self::Triangle),
            2 => Some(Self::Square),
            3 => Some(Self::Saw),
            4 => Some(Self::Noise),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "sine" => Some(Self::Sine),
            "triangle" => Some(Self::Triangle),
            "square" => Some(Self::Square),
            "saw" => Some(Self::Saw),
            "noise" => Some(Self::Noise),
            _ => None,
        }
    }
}

/// Main-layer filter type (`CANVAS-LIMITS.md` G-7). Only meaningful with `q > 0`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum SynthFilter {
    Low = 0,
    Band = 1,
    High = 2,
}

impl SynthFilter {
    pub const fn from_byte(b: u8) -> Option<Self> {
        match b {
            0 => Some(Self::Low),
            1 => Some(Self::Band),
            2 => Some(Self::High),
            _ => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "low" => Some(Self::Low),
            "band" => Some(Self::Band),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

/// Key identifying a patch for `fx_table` deduplication: wave, filter, all 16 numeric fields.
pub type SynthKey = (u8, u8, [u64; 16]);

/// Validated `sfx.synth` patch stored in `MBC1` `ext_table.fx_table`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SynthPatch {
    pub wave: SynthWave,
    pub freq: f64,
    pub to: f64,
    pub attack: f64,
    pub decay: f64,
    pub sustain: f64,
    pub hold: f64,
    pub release: f64,
    pub gain: f64,
    pub cutoff: f64,
    pub vibrato_depth: f64,
    pub vibrato_rate: f64,
    /// G-7: main-layer filter type; `Band`/`High` need `q > 0`.
    pub filter: SynthFilter,
    /// G-7: `0` = legacy one-pole low-pass; `0.5..=12` = TPT state-variable filter at `cutoff`.
    pub q: f64,
    /// G-7: noise-layer volume `0..=1`.
    pub noise: f64,
    /// G-7: noise-layer band-pass centre in Hz.
    pub noise_center: f64,
    /// G-7: noise-layer band-pass Q.
    pub noise_q: f64,
    /// G-7: noise-layer exponential decay time constant in seconds.
    pub noise_decay: f64,
}

impl Default for SynthPatch {
    fn default() -> Self {
        Self {
            wave: SynthWave::Sine,
            freq: 440.0,
            to: 440.0,
            attack: 0.005,
            decay: 0.1,
            sustain: 0.5,
            hold: 0.0,
            release: 0.1,
            gain: 0.8,
            cutoff: 12_000.0,
            vibrato_depth: 0.0,
            vibrato_rate: 0.0,
            filter: SynthFilter::Low,
            q: 0.0,
            noise: 0.0,
            noise_center: 3000.0,
            noise_q: 1.0,
            noise_decay: 0.05,
        }
    }
}

impl SynthPatch {
    /// Checks every numeric range and total duration (`CANVAS.md` §9.2).
    /// Returns the offending field name and rule on failure.
    pub fn validate(&self) -> Result<(), (&'static str, &'static str)> {
        let range = |v: f64, lo: f64, hi: f64| v.is_finite() && (lo..=hi).contains(&v);
        if !range(self.freq, 40.0, 8000.0) {
            return Err(("freq", "40..=8000 Hz"));
        }
        if !range(self.to, 40.0, 8000.0) {
            return Err(("to", "40..=8000 Hz"));
        }
        if !range(self.attack, 0.0, 1.0) {
            return Err(("attack", "0..=1 s"));
        }
        if !range(self.decay, 0.0, 1.0) {
            return Err(("decay", "0..=1 s"));
        }
        if !range(self.sustain, 0.0, 1.0) {
            return Err(("sustain", "0..=1"));
        }
        if !range(self.hold, 0.0, 1.0) {
            return Err(("hold", "0..=1 s"));
        }
        if !range(self.release, 0.0, 1.0) {
            return Err(("release", "0..=1 s"));
        }
        if self.attack + self.decay + self.hold + self.release > FX_MAX_DURATION_SEC {
            return Err(("release", "attack + decay + hold + release <= 2 s"));
        }
        if !range(self.gain, 0.0, 1.0) {
            return Err(("gain", "0..=1"));
        }
        if !range(self.cutoff, 100.0, 12_000.0) {
            return Err(("cutoff", "100..=12000 Hz"));
        }
        if !range(self.vibrato_depth, 0.0, 1.0) {
            return Err(("vibrato", "depth 0..=1 semitones"));
        }
        if !range(self.vibrato_rate, 0.0, 12.0) {
            return Err(("vibrato", "rate 0..=12 Hz"));
        }
        if !(self.q == 0.0 || range(self.q, 0.5, 12.0)) {
            return Err(("q", "0 or 0.5..=12"));
        }
        if self.filter != SynthFilter::Low && self.q == 0.0 {
            return Err(("filter", "`band`/`high` need q >= 0.5"));
        }
        if !range(self.noise, 0.0, 1.0) {
            return Err(("noise", "0..=1"));
        }
        if !range(self.noise_center, 100.0, 12_000.0) {
            return Err(("noiseBand", "center 100..=12000 Hz"));
        }
        if !range(self.noise_q, 0.5, 12.0) {
            return Err(("noiseBand", "q 0.5..=12"));
        }
        if !range(self.noise_decay, 0.002, 1.0) {
            return Err(("noiseDecay", "0.002..=1 s"));
        }
        Ok(())
    }

    /// `true` when a per-call seed can change the sound: the noise wave or the noise layer.
    /// Hosts key their PCM cache on the seed only for such patches, and the VM sends seed 0 for the rest.
    pub fn has_noise_source(&self) -> bool {
        self.wave == SynthWave::Noise || self.noise > 0.0
    }

    /// `true` when any G-7 field differs from its default, so the patch needs `fx_table` tag 2.
    pub fn uses_v2(&self) -> bool {
        let d = Self::default();
        self.filter != d.filter
            || self.q != d.q
            || self.noise != d.noise
            || self.noise_center != d.noise_center
            || self.noise_q != d.noise_q
            || self.noise_decay != d.noise_decay
    }

    /// The numeric fields in `SynthPatch2` wire order: [`Self::values`] then
    /// `q, noise, noise_center, noise_q, noise_decay`.
    pub fn values_v2(&self) -> [f64; 16] {
        let v = self.values();
        [
            v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10], self.q, self.noise, self.noise_center,
            self.noise_q, self.noise_decay,
        ]
    }

    /// The numeric fields in `fx_table` wire order.
    pub fn values(&self) -> [f64; 11] {
        [
            self.freq,
            self.to,
            self.attack,
            self.decay,
            self.sustain,
            self.hold,
            self.release,
            self.gain,
            self.cutoff,
            self.vibrato_depth,
            self.vibrato_rate,
        ]
    }

    pub fn from_values(wave: SynthWave, v: [f64; 11]) -> Self {
        let [freq, to, attack, decay, sustain, hold, release, gain, cutoff, vibrato_depth, vibrato_rate] = v;
        Self { wave, vibrato_depth, vibrato_rate, freq, to, attack, decay, sustain, hold, release, gain, cutoff, ..Self::default() }
    }

    /// Inverse of [`Self::values_v2`] (`fx_table` tag 2).
    pub fn from_values_v2(wave: SynthWave, filter: SynthFilter, v: [f64; 16]) -> Self {
        let legacy = [v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8], v[9], v[10]];
        Self {
            filter,
            q: v[11],
            noise: v[12],
            noise_center: v[13],
            noise_q: v[14],
            noise_decay: v[15],
            ..Self::from_values(wave, legacy)
        }
    }

    /// Canonical bit-level key for deduplicating identical patches in `fx_table`.
    pub fn canonical_key(&self) -> SynthKey {
        // `+ 0.0` folds `-0.0` onto `0.0`.
        (self.wave as u8, self.filter as u8, self.values_v2().map(|x| (x + 0.0).to_bits()))
    }

    /// Exact sample count produced by [`synthesize_pcm`] at 48 kHz.
    pub fn sample_count(&self) -> usize {
        let sr = FX_SAMPLE_RATE as f64;
        let n_a = (self.attack * sr).round() as usize;
        let n_d = (self.decay * sr).round() as usize;
        let n_h = (self.hold * sr).round() as usize;
        let n_r = (self.release * sr).round() as usize;
        (n_a + n_d + n_h + n_r).min(FX_MAX_SAMPLES)
    }
}

/// Decoded `MPLStepOut.sfx[i]` (`u32`, `CANVAS.md` §9.2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SfxCmd {
    /// Kind 0: `sfx.play(name, {gain})`.
    Play { sound: u8, gain: u8 },
    /// Kind 1: `sfx.note(degree, {scale, voice, octave, gain})`.
    Note { voice: u8, scale: u8, note_num: u8, gain: u8 },
    /// Kind 2: `sfx.synth(patch, {pitch, gain, seed})`. `pitch` is in `-24..=24`, `seed` in `0..=15`.
    Synth { fx_index: u8, pitch: i8, gain: u8, seed: u8 },
}

/// Encodes `sfx.play` into `MPLStepOut.sfx[]` (`u32`, bits 30–31 = 0).
pub const fn encode_sfx_play(sound: u8, gain: u8) -> u32 {
    ((gain as u32 & 0x0F) << 8) | (sound as u32)
}

/// Encodes `sfx.note` into `MPLStepOut.sfx[]` (`u32`, bits 30–31 = 1).
pub const fn encode_sfx_note(voice: u8, scale: u8, note_num: u8, gain: u8) -> u32 {
    (1u32 << 30)
        | ((voice as u32 & 0x0F) << 11)
        | ((scale as u32 & 0x03) << 9)
        | ((note_num as u32 & 0x1F) << 4)
        | (gain as u32 & 0x0F)
}

/// Encodes `sfx.synth` into `MPLStepOut.sfx[]` (`u32`, bits 30–31 = 2).
/// `pitch` is clamped to `-24..=24` and stored biased by `+24` in bits 6–11; `seed` (G-7,
/// `0..=15`) sits in bits 16–19, which a host that predates G-7 ignores (it plays seed 0).
pub const fn encode_sfx_synth(fx_index: u8, pitch: i8, gain: u8, seed: u8) -> u32 {
    let clamped_pitch = if pitch < -24 {
        -24
    } else if pitch > 24 {
        24
    } else {
        pitch
    };
    let biased = (clamped_pitch + 24) as u32;
    (2u32 << 30) | ((seed as u32 & 0x0F) << 16) | ((gain as u32 & 0x0F) << 12) | ((biased & 0x3F) << 6) | (fx_index as u32 & 0x3F)
}

/// Decodes a `u32` `sfx[]` entry; kind `3` (reserved) returns `None` (`CANVAS.md` §9.2).
pub const fn decode_sfx_cmd(word: u32) -> Option<SfxCmd> {
    match word >> 30 {
        0 => Some(SfxCmd::Play {
            sound: (word & 0xFF) as u8,
            gain: ((word >> 8) & 0x0F) as u8,
        }),
        1 => Some(SfxCmd::Note {
            voice: ((word >> 11) & 0x0F) as u8,
            scale: ((word >> 9) & 0x03) as u8,
            note_num: ((word >> 4) & 0x1F) as u8,
            gain: (word & 0x0F) as u8,
        }),
        2 => {
            let biased = ((word >> 6) & 0x3F) as i8;
            if biased > 48 {
                return None;
            }
            Some(SfxCmd::Synth {
                fx_index: (word & 0x3F) as u8,
                pitch: biased - 24,
                gain: ((word >> 12) & 0x0F) as u8,
                seed: ((word >> 16) & 0x0F) as u8,
            })
        }
        _ => None,
    }
}

/// Deterministic 48 kHz mono 16-bit PCM synthesis for a validated [`SynthPatch`].
///
/// Uses [`crate::fold::math`] exclusively (no host libm calls) for bit-exact
/// cross-architecture parity (`CANVAS.md` §9.2, `T-33`).
pub fn synthesize_pcm(patch: &SynthPatch, semitone: i32) -> Vec<i16> {
    synthesize_pcm_seeded(patch, semitone, 0)
}

/// [`synthesize_pcm`] with the per-call LFSR `seed` (`0..=15`, G-7).
pub fn synthesize_pcm_seeded(patch: &SynthPatch, semitone: i32, seed: u8) -> Vec<i16> {
    let n = patch.sample_count();
    let mut out = vec![0i16; n];
    synthesize_pcm_into_seeded(patch, semitone, seed, &mut out);
    out
}

/// Writes deterministic 48 kHz mono `i16` samples into `out` (must have length
/// `>= patch.sample_count()`). Returns the number of samples written. Seed 0.
pub fn synthesize_pcm_into(patch: &SynthPatch, semitone: i32, out: &mut [i16]) -> usize {
    synthesize_pcm_into_seeded(patch, semitone, 0, out)
}

/// Zavalishin TPT state-variable filter (G-7). `k = 1 / q`; outputs are the low-pass, the
/// unity-gain band-pass (`k * v1`) and the high-pass of one input sample.
struct Svf {
    a1: f64,
    a2: f64,
    a3: f64,
    k: f64,
    ic1: f64,
    ic2: f64,
}

impl Svf {
    fn new(fc: f64, q: f64) -> Self {
        let g = math::tan(std::f64::consts::PI * fc / f64::from(FX_SAMPLE_RATE));
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self { a1, a2, a3: g * a2, k, ic1: 0.0, ic2: 0.0 }
    }

    /// Returns `(low, band, high)`.
    fn tick(&mut self, v0: f64) -> (f64, f64, f64) {
        let v3 = v0 - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (v2, self.k * v1, v0 - self.k * v1 - v2)
    }
}

/// [`synthesize_pcm_into`] with the per-call LFSR `seed` (`0..=15`, G-7). Seed 0 with a legacy
/// patch (`q = 0`, `noise = 0`) is sample-for-sample the pre-G-7 sound.
pub fn synthesize_pcm_into_seeded(patch: &SynthPatch, semitone: i32, seed: u8, out: &mut [i16]) -> usize {
    let sr = FX_SAMPLE_RATE as f64;
    let n_a = (patch.attack * sr).round() as usize;
    let n_d = (patch.decay * sr).round() as usize;
    let n_h = (patch.hold * sr).round() as usize;
    let n_r = (patch.release * sr).round() as usize;
    let n_total = (n_a + n_d + n_h + n_r).min(FX_MAX_SAMPLES);
    if n_total == 0 {
        return 0;
    }

    let semi = semitone.clamp(-24, 24);
    let pitch_mult = math::pow(2.0, f64::from(semi) / 12.0);
    let f0 = patch.freq * pitch_mult;
    let f1 = patch.to * pitch_mult;
    let n_glide = n_a + n_d + n_h;
    let has_glide = n_glide > 0 && f0 != f1;
    let ln_glide_ratio = if has_glide { math::log(f1 / f0) } else { 0.0 };

    let has_vib = patch.vibrato_depth > 0.0 && patch.vibrato_rate > 0.0;
    let two_pi = 2.0 * std::f64::consts::PI;
    // 1-pole RC low-pass coefficient: alpha = 1 - exp(-2*pi*cutoff/sr).
    let lp_alpha = 1.0 - math::exp(-two_pi * patch.cutoff / sr);
    // Exponential ADSR shaping constant: u(frac) = (1 - exp(-5*frac)) / (1 - exp(-5)).
    let exp_denom = 1.0 - math::exp(-5.0);

    let mut phase: f64 = 0.0;
    let mut lp_state: f64 = 0.0;
    let main_seed = FX_SEED_STATES[usize::from(seed.min(FX_MAX_SEED))];
    let mut lfsr: u16 = main_seed;
    let mut lfsr2: u16 = lfsr_advance(main_seed, FX_NOISE_LAYER_OFFSET);
    let mut svf = (patch.q > 0.0).then(|| Svf::new(patch.cutoff, patch.q));
    let mut noise_svf = (patch.noise > 0.0).then(|| Svf::new(patch.noise_center, patch.noise_q));
    let noise_decay_per_sample = math::exp(-1.0 / (patch.noise_decay * sr));
    let mut noise_env = 1.0f64;
    let mut pre_release_env: f64 = if n_a == 0 && n_d == 0 { patch.sustain } else { 0.0 };

    for (i, slot) in out.iter_mut().take(n_total).enumerate() {
        // 1. Envelope (linear attack, exp decay, flat hold, exp release).
        let env = if i < n_a {
            let e = ((i as f64) + 1.0) / (n_a as f64);
            pre_release_env = e;
            e
        } else if i < n_a + n_d {
            let frac = (((i - n_a) as f64) + 1.0) / (n_d as f64);
            let k = (1.0 - math::exp(-5.0 * frac)) / exp_denom;
            let e = 1.0 + (patch.sustain - 1.0) * k;
            pre_release_env = e;
            e
        } else if i < n_glide {
            pre_release_env = patch.sustain;
            patch.sustain
        } else {
            let frac = (((i - n_glide) as f64) + 1.0) / (n_r.max(1) as f64);
            let k = (1.0 - math::exp(-5.0 * frac)) / exp_denom;
            pre_release_env * (1.0 - k)
        };

        // 2. Instantaneous frequency (exponential glide + sine vibrato in semitones).
        let f_base = if !has_glide || i >= n_glide {
            f1
        } else {
            let g = (i as f64) / (n_glide as f64);
            f0 * math::exp(ln_glide_ratio * g)
        };
        let f_inst = if has_vib {
            let vib_semi = patch.vibrato_depth * math::sin(two_pi * patch.vibrato_rate * (i as f64) / sr);
            f_base * math::pow(2.0, vib_semi / 12.0)
        } else {
            f_base
        };
        let f_clamped = f_inst.clamp(1.0, 23_999.0);

        // 3. Oscillator sample in [-1, 1].
        let raw = match patch.wave {
            SynthWave::Sine => math::sin(two_pi * phase),
            SynthWave::Triangle => {
                let p = phase + 0.25;
                let p = p - p.floor();
                4.0 * (p - 0.5).abs() - 1.0
            }
            SynthWave::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            SynthWave::Saw => 2.0 * phase - 1.0,
            SynthWave::Noise => lfsr_next(&mut lfsr),
        };

        phase += f_clamped / sr;
        if phase >= 1.0 {
            phase -= phase.floor();
        }

        // 4. Main-layer filter: the legacy 1-pole low-pass, or the resonant SVF when `q > 0`.
        let filtered = match svf.as_mut() {
            None => {
                lp_state += lp_alpha * (raw - lp_state);
                lp_state
            }
            Some(f) => {
                let (low, band, high) = f.tick(raw);
                match patch.filter {
                    SynthFilter::Low => low,
                    SynthFilter::Band => band,
                    SynthFilter::High => high,
                }
            }
        };
        let mut mix = filtered * env;

        // 5. Noise layer: own LFSR, own band-pass, own exponential decay from the attack.
        if let Some(f) = noise_svf.as_mut() {
            let (_, band, _) = f.tick(lfsr_next(&mut lfsr2));
            mix += band * patch.noise * noise_env;
            noise_env *= noise_decay_per_sample;
        }

        // 6. Gain & s16 quantization.
        let sample = (mix * patch.gain).clamp(-1.0, 1.0);
        *slot = (sample * 32_767.0).round().clamp(-32_768.0, 32_767.0) as i16;
    }
    n_total
}

/// Deterministic FNV-1a 64-bit hash over little-endian PCM bytes (`T-33`).
pub fn pcm_hash_fnv1a64(samples: &[i16]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for &s in samples {
        for b in s.to_le_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
    h
}

/// Release of the mixer's peak limiter: one-pole smoothing back toward unity gain, `1/2400` of the
/// gap per sample (τ = 50 ms at 48 kHz). The attack is instant, so no sample exceeds the ceiling.
const LIMITER_RELEASE: f64 = 1.0 / 2400.0;

/// One sounding voice of [`FxMixer`].
#[derive(Debug)]
struct MixVoice<S> {
    id: u64,
    pcm: S,
    cursor: usize,
    /// `gain × FX_PEAK_LIMIT_LINEAR / 32767`: a gain-1 full-scale voice peaks at −12 dBFS.
    scale: f64,
}

/// The one 8-voice mixer of `CANVAS.md` §9.3, shared by the FFI (`mpl_vm_mixer_*`, PCM borrowed
/// from the host until its voice ends) and Rust callers (owned `Vec<i16>`).
///
/// Voices sum with −12 dBFS headroom (a gain-1 full-scale voice peaks at −12 dBFS); a peak limiter
/// (instant attack, 50 ms one-pole release) holds the sum at ≤ −12 dBFS; `volume` scales it and the
/// sample truncates toward zero, so `|out| ≤ 8230 × volume` ([`FX_PEAK_LIMIT_I16`]). A start beyond 8
/// sounding voices steals the oldest. Deterministic, and allocation-free after [`FxMixer::new`]
/// unless dropping a stolen or finished `S` frees memory (an owned `Vec`).
#[derive(Debug)]
pub struct FxMixer<S = Vec<i16>> {
    /// Start order, oldest first; created with capacity [`FX_MAX_VOICES`] and never grown.
    voices: Vec<MixVoice<S>>,
    limiter_gain: f64,
}

impl<S: AsRef<[i16]>> Default for FxMixer<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: AsRef<[i16]>> FxMixer<S> {
    pub fn new() -> Self {
        Self { voices: Vec::with_capacity(FX_MAX_VOICES), limiter_gain: 1.0 }
    }

    /// Starts voice `id` at the next mixed frame with `gain` in `0..=1`. A 9th sounding voice
    /// steals the oldest, whose id goes to `ended`; empty PCM ends at once and steals nothing.
    pub fn start(&mut self, id: u64, pcm: S, gain: f64, mut ended: impl FnMut(u64)) {
        debug_assert!((0.0..=1.0).contains(&gain), "mixer voice {id}: gain {gain} outside 0..=1");
        if pcm.as_ref().is_empty() {
            ended(id);
            return;
        }
        if self.voices.len() == FX_MAX_VOICES {
            ended(self.voices.remove(0).id);
        }
        self.voices.push(MixVoice { id, pcm, cursor: 0, scale: gain * FX_PEAK_LIMIT_LINEAR / 32_767.0 });
    }

    /// Mixes `out.len()` mono 48 kHz frames at `volume` in `0..=1`; voices that play their last
    /// sample in this buffer go to `ended` in start order.
    pub fn mix(&mut self, out: &mut [i16], volume: f64, mut ended: impl FnMut(u64)) {
        debug_assert!((0.0..=1.0).contains(&volume), "mixer volume {volume} outside 0..=1");
        for slot in out.iter_mut() {
            let mut sum = 0.0f64;
            for v in &mut self.voices {
                let pcm = v.pcm.as_ref();
                if v.cursor < pcm.len() {
                    sum += f64::from(pcm[v.cursor]) * v.scale;
                    v.cursor += 1;
                }
            }
            let peak = sum.abs();
            let target = if peak > FX_PEAK_LIMIT_LINEAR { FX_PEAK_LIMIT_LINEAR / peak } else { 1.0 };
            // Release never overshoots `target`, so |sum × limiter_gain| ≤ −12 dBFS on every sample.
            self.limiter_gain = if target < self.limiter_gain {
                target
            } else {
                self.limiter_gain + (target - self.limiter_gain) * LIMITER_RELEASE
            };
            // `as` truncates toward zero: ≤ 0.2511886 × 32767 = 8230.9… becomes ≤ 8230.
            *slot = (sum * self.limiter_gain * volume * 32_767.0) as i16;
        }
        self.voices.retain(|v| {
            let done = v.cursor == v.pcm.as_ref().len();
            if done {
                ended(v.id);
            }
            !done
        });
    }

    pub fn active_voices(&self) -> usize {
        self.voices.len()
    }

    /// Ids of the sounding voices in start order (oldest first).
    pub fn active_voice_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.voices.iter().map(|v| v.id)
    }
}
