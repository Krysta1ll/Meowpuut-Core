//! The built-in shader kernels (`SHADER_DEF` kinds 1..5) as the three replayers run them, measured against
//! `shader_proof::builtin_proof`.
//!
//! The flash gate does not judge a shader's clock by sampling it: it trusts `builtin_proof`'s bound of the total
//! variation of luminance a second. That bound is only as good as its model of the kernels, and the kernels live in
//! three places that do not agree with each other or with `MDL1.md` §7. This file ports each kernel's colour and alpha
//! (the parts the clock reaches) line for line, composites it the way its replayer does over a still underlay, and
//! measures what the meter would see: the relative luminance of the composite (sRGB decoded as the meter's LUT does),
//! its largest total variation inside any one second, and the same for the saturated-red quantity `R - G - B`. The
//! proof must claim at least that much at every setting the schema or a Mew source can write.
//!
//! Sources ported (re-read them when a kernel changes; the asserts below fail when a port drifts from a bound):
//! - Core reference raster: `meowpuut-kdl/src/raster.rs` `draw_shader_box_in` (1756-1781).
//! - iOS Metal: `Meowpuut-iOS/Sources/Mdl1Shaders.swift` `hash21` / `valueNoise` (948-963) and
//!   `mdl1ProcShaderColor` (965-1034); `Mdl1MetalReplayer.swift:2245-2262` passes `opacity * alpha`, the straight key
//!   colour, and `time * speed`.
//! - Android AGSL / GLES: `MdlShaders.kt` `hash21` / `valueNoise` (247-262), `evalBuiltinProcedural` (264-316), and the
//!   key-colour composite of `AGSL_BUILTIN_PROC` (542-543) and the GLES twin (757-758); `MdlAgslReplayer.kt:1538` and
//!   `MdlGles3Ext.kt:168-170` pass `timeSec * speed`.

use meowpuut_kdl::shader_proof::{builtin_proof, ShaderRefusal, BUILTIN_K, RED_TV_LIMIT, TV_LIMIT};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Host {
    Core,
    Ios,
    Android,
}

const HOSTS: [Host; 3] = [Host::Core, Host::Ios, Host::Android];

fn fract(x: f32) -> f32 {
    x - x.floor()
}

fn mix(a: f32, b: f32, w: f32) -> f32 {
    a * (1.0 - w) + b * w
}

fn mix3(a: [f32; 3], b: [f32; 3], w: f32) -> [f32; 3] {
    [mix(a[0], b[0], w), mix(a[1], b[1], w), mix(a[2], b[2], w)]
}

const WHITE: [f32; 3] = [1.0; 3];

/// `Mdl1Shaders.swift:948-952`.
fn hash_ios(x: f32, y: f32) -> f32 {
    let (mut px, mut py) = (fract(x * 123.34), fract(y * 456.21));
    let d = px * (px + 45.32) + py * (py + 45.32);
    px += d;
    py += d;
    fract(px * py)
}

/// `MdlShaders.kt:247-251`.
fn hash_android(x: f32, y: f32) -> f32 {
    let (mut a, mut b, mut c) = (fract(x * 0.1031), fract(y * 0.1031), fract(x * 0.1031));
    // p3 += dot(p3, p3.yzx + 33.33)
    let d = a * (b + 33.33) + b * (c + 33.33) + c * (a + 33.33);
    a += d;
    b += d;
    c += d;
    fract((a + b) * c)
}

/// `valueNoise` of either host (`Mdl1Shaders.swift:954-963`, `MdlShaders.kt:253-262`): the same lattice, its own hash.
fn value_noise(hash: fn(f32, f32) -> f32, x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (a, b, c, d) = (hash(ix, iy), hash(ix + 1.0, iy), hash(ix, iy + 1.0), hash(ix + 1.0, iy + 1.0));
    mix(mix(a, b, ux), mix(c, d, ux), uy)
}

/// What one shader op is drawn with, besides the clock.
#[derive(Clone, Copy, Debug)]
struct Look {
    /// `SHADER_DEF` accent (the theme's tint), straight sRGB.
    acc: [f32; 3],
    /// `SHADE_RECT` key colour (the deck fill for a theme's `shader:` line), straight sRGB and alpha.
    key: [f32; 4],
    /// What lies under the shader box, opaque sRGB (the meter's black and white backdrops, or the deck's own layers).
    under: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
struct Setting {
    kind: u8,
    /// `SHADER_DEF.opacity`, times the scope's alpha.
    opacity: f32,
    speed: f32,
    intensity: f32,
    scale: f32,
    /// The typing energy (a tap input, 0..1: `exp(-age / 300 ms)` in the gate's replay).
    energy: f32,
}

/// The premultiplied sRGB colour the host writes for one pixel at `uv`, clock `clock_s` seconds, no hit in play.
fn kernel(host: Host, s: &Setting, look: &Look, u: f32, v: f32, clock_s: f32) -> [f32; 4] {
    let (k, acc, key) = (s.intensity, look.acc, look.key);
    let kc = [key[0], key[1], key[2]];
    match host {
        Host::Core => {
            // raster.rs:1756-1781. Kinds 3 and 4 fall through to the liquidGlass arm.
            let t = clock_s * s.speed;
            let sc = s.scale;
            let base_a = key[3] * s.opacity;
            let rgb = match s.kind {
                2 => {
                    let wv = 0.5 + 0.5 * ((u - 0.5).hypot(v - 0.5) * 18.0 * sc - t * 2.6).sin();
                    mix3(kc, acc, 0.3 * wv)
                }
                5 => {
                    let ph = std::f32::consts::TAU * (sc * (u * 0.8 + v * 0.5) + 0.18 * (t + v * 4.0).sin());
                    [0.5 + 0.5 * ph.cos(), 0.5 + 0.5 * (ph + 2.094).cos(), 0.5 + 0.5 * (ph + 4.188).cos()]
                }
                _ => {
                    let band = 0.5 + 0.5 * ((u * 5.2 + v * 3.4) * sc + t * 1.4 + 0.6 * (v * 6.0 * sc - t).sin()).sin();
                    mix3(kc, acc, (band * 0.45 * k).clamp(0.0, 1.0))
                }
            };
            [rgb[0] * base_a, rgb[1] * base_a, rgb[2] * base_a, base_a]
        }
        Host::Ios => {
            // Mdl1Shaders.swift:965-1034 (no hit: `react.w >= 1`).
            let t = clock_s * s.speed;
            let sc = s.scale.max(0.1);
            let has_key = key[3] > 0.001;
            let mut alpha = s.opacity * if has_key { key[3] } else { 1.0 };
            let rgb = match s.kind {
                1 => {
                    let band = 0.5 + 0.5 * ((u * 5.2 + v * 3.4) * sc + t * 1.4 + 0.6 * (v * 6.0 * sc - t).sin()).sin();
                    if has_key {
                        mix3(kc, acc, (band * 0.45 * k).clamp(0.0, 1.0))
                    } else {
                        alpha *= (0.25 + 0.55 * band * k).clamp(0.0, 1.0);
                        mix3(acc, WHITE, band * 0.45 * k)
                    }
                }
                2 => {
                    let idle = 0.5 + 0.5 * ((u - 0.5).hypot(v - 0.5) * 18.0 * sc - t * 2.6).sin();
                    if has_key {
                        mix3(kc, acc, idle.clamp(0.0, 1.0) * 0.3 * k)
                    } else {
                        let w = (idle * 0.45).clamp(0.0, 1.0) * k;
                        alpha *= (0.2 + w * 0.65).clamp(0.0, 1.0);
                        mix3(acc, WHITE, w * 0.5)
                    }
                }
                3 => {
                    let n = value_noise(hash_ios, u * 4.0 * sc + t * 0.3, v * 4.0 * sc - t * 0.2) * 0.65
                        + value_noise(hash_ios, u * 8.0 * sc - t * 0.4, v * 8.0 * sc - t * 0.25) * 0.35;
                    let w = (n * k * (1.0 + s.energy * 0.35)).clamp(0.0, 1.0);
                    if has_key {
                        mix3(kc, acc, w * 0.55)
                    } else {
                        alpha *= (w * 0.85).clamp(0.0, 1.0);
                        mix3([acc[0] * 0.5, acc[1] * 0.5, acc[2] * 0.5], acc, w)
                    }
                }
                4 => {
                    let sheen = 0.5 + 0.5 * ((u * 0.7 + v * 0.7) * 9.0 * sc + t * 0.8).sin();
                    let grain = (hash_ios((u * 160.0).floor(), (v * 160.0).floor()) - 0.5) * 0.12;
                    let base = if has_key { mix3(kc, acc, sheen * 0.35 * k) } else { mix3(acc, WHITE, sheen * 0.35 * k) };
                    if !has_key {
                        alpha *= (0.22 + sheen * 0.35 * k).clamp(0.0, 1.0);
                    }
                    base.map(|c| (c + grain).clamp(0.0, 1.0))
                }
                _ => {
                    let phase = sc * (u * 0.8 + v * 0.5) + 0.18 * (t + v * 4.0).sin();
                    let irid = [0.0f32, 0.33, 0.67].map(|o| 0.5 + 0.5 * (6.28318 * (phase + o)).cos());
                    if has_key {
                        irid
                    } else {
                        alpha *= (0.35 + 0.45 * k).clamp(0.0, 1.0);
                        mix3(acc, irid, (0.65 * k).clamp(0.0, 1.0))
                    }
                }
            };
            let a = alpha.clamp(0.0, 1.0);
            [rgb[0] * a, rgb[1] * a, rgb[2] * a, a]
        }
        Host::Android => {
            // MdlShaders.kt:264-316, then 542-543 (no hit: `uHitAge` outside 0..1).
            let t = clock_s * s.speed;
            let (sc, o) = (s.scale, s.opacity);
            let (rgb, a) = match s.kind {
                1 => {
                    let band = 0.5 + 0.5 * ((u * 5.2 + v * 3.4) * sc + t * 1.4 + 0.6 * (v * 6.0 * sc - t).sin()).sin();
                    let spec = band.clamp(0.0, 1.0).powi(2) * k;
                    (mix3(acc, WHITE, (spec * 0.55).clamp(0.0, 1.0)), (spec * 0.45 * o).clamp(0.0, 1.0))
                }
                2 => {
                    let idle = 0.5 + 0.5 * ((u - 0.5).hypot(v - 0.5) * 18.0 * sc - t * 2.6).sin();
                    let w = (idle * 0.25 * k).clamp(0.0, 1.0);
                    (acc, (w * o).clamp(0.0, 1.0))
                }
                3 => {
                    let n = value_noise(hash_android, u * 4.0 * sc + t * 0.2, v * 4.0 * sc - t * 0.15) * 0.6
                        + value_noise(hash_android, u * 8.0 * sc - t * 0.3, v * 8.0 * sc - t * 0.25) * 0.4;
                    (acc.map(|c| c * (0.7 + 0.3 * n)), (n * (0.35 + 0.45 * s.energy) * k * o).clamp(0.0, 1.0))
                }
                4 => {
                    let diag = 0.5 + 0.5 * ((u * 0.7 + v * 0.7) * 12.0 * sc + t * 0.4).sin();
                    let grain = (hash_android((u * 256.0).floor(), (v * 256.0).floor()) - 0.5) * 0.08;
                    (acc.map(|c| (c * (0.85 + 0.25 * diag) + grain).clamp(0.0, 1.0)), ((0.22 + 0.18 * diag) * k * o).clamp(0.0, 1.0))
                }
                _ => {
                    let phase = sc * (u * 0.8 + v * 0.5) + 0.18 * (t + v * 4.0).sin();
                    let irid = [0.0f32, 0.33, 0.67].map(|off| 0.5 + 0.5 * (6.28318 * (phase + off)).cos());
                    (mix3(acc, irid, 0.65), (0.42 * k * o).clamp(0.0, 1.0))
                }
            };
            let out_a = key[3] * o;
            let c = [0, 1, 2].map(|i| (rgb[i] * a + kc[i] * (1.0 - a)) * out_a);
            [c[0], c[1], c[2], out_a]
        }
    }
}

fn srgb_lin(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// The meter's quantities of one composited pixel: relative luminance, and `R - G - B` when it is saturated red
/// (`R / (R + G + B) >= 0.8`, `flash.rs` `FlashMeter::push`).
fn meter(p: [f32; 4], under: [f32; 3]) -> (f32, Option<f32>) {
    let c = [0, 1, 2].map(|i| (p[i] + under[i] * (1.0 - p[3])).clamp(0.0, 1.0));
    let lum = 0.2126 * srgb_lin(c[0]) + 0.7152 * srgb_lin(c[1]) + 0.0722 * srgb_lin(c[2]);
    let sum = c[0] + c[1] + c[2];
    (lum, (sum > 0.0 && c[0] / sum >= 0.8).then_some(c[0] - c[1] - c[2]))
}

/// Display refresh the clock is sampled at: twice the fastest panel, so every smooth swing is resolved.
const HZ: usize = 240;

#[derive(Clone, Copy, Debug, Default)]
struct Measured {
    /// Most total variation of luminance in any one second, at any pixel.
    tv: f32,
    /// The same for `R - G - B` while saturated red.
    red_tv: f32,
    /// The steepest change of luminance between two frames, per second of clock.
    peak: f32,
    /// The same for `R - G - B` while saturated red.
    red_peak: f32,
}

/// Watches a `grid x grid` lattice of pixels for `seconds` of clock and returns the worst one-second window.
fn measure(host: Host, s: &Setting, look: &Look, grid: usize, seconds: usize) -> Measured {
    let n = seconds * HZ;
    let mut worst = Measured::default();
    let mut lum_d = vec![0.0f32; n];
    let mut red_d = vec![0.0f32; n];
    for iu in 0..grid {
        for iv in 0..grid {
            // Off the lattice's own spacing, so a hash cell edge or a symmetric centre is not the only thing seen.
            let (u, v) = ((iu as f32 + 0.37) / grid as f32, (iv as f32 + 0.61) / grid as f32);
            let (mut prev_l, mut prev_r) = meter(kernel(host, s, look, u, v, 0.0), look.under);
            for (i, (ld, rd)) in lum_d.iter_mut().zip(red_d.iter_mut()).enumerate() {
                let (l, r) = meter(kernel(host, s, look, u, v, (i + 1) as f32 / HZ as f32), look.under);
                *ld = (l - prev_l).abs();
                *rd = match (prev_r, r) {
                    (Some(a), Some(b)) => (b - a).abs(),
                    _ => 0.0,
                };
                (prev_l, prev_r) = (l, r);
            }
            worst.peak = worst.peak.max(lum_d.iter().fold(0.0f32, |m, &d| m.max(d)) * HZ as f32);
            worst.red_peak = worst.red_peak.max(red_d.iter().fold(0.0f32, |m, &d| m.max(d)) * HZ as f32);
            let (mut wl, mut wr) = (lum_d[..HZ].iter().sum::<f32>(), red_d[..HZ].iter().sum::<f32>());
            worst.tv = worst.tv.max(wl);
            worst.red_tv = worst.red_tv.max(wr);
            for i in HZ..n {
                wl += lum_d[i] - lum_d[i - HZ];
                wr += red_d[i] - red_d[i - HZ];
                worst.tv = worst.tv.max(wl);
                worst.red_tv = worst.red_tv.max(wr);
            }
        }
    }
    worst
}

const BLACK: [f32; 3] = [0.0; 3];
const RED: [f32; 3] = [1.0, 0.0, 0.0];

/// Accents, key colours (a transparent one takes iOS's no-key branch; a translucent one lets the underlay show) and
/// underlays. Luminance is a weighted sum of per-channel functions of that channel's colours and the shared state, so
/// its worst rate is reached by a grey look: a lattice of greys covers it. Saturated looks are added for the red rule.
fn looks(step: f32) -> Vec<Look> {
    let n = (1.0 / step).round() as usize;
    let lv: Vec<f32> = (0..=n).map(|i| i as f32 / n as f32).collect();
    let mut out = Vec::new();
    for &a in &lv {
        for &kc in &lv {
            for ka in [1.0f32, 0.6, 0.3, 0.0] {
                if ka == 0.0 && kc != 0.0 {
                    continue;
                }
                for un in [0.0f32, 0.5, 1.0] {
                    out.push(Look { acc: [a; 3], key: [kc, kc, kc, ka], under: [un; 3] });
                }
            }
        }
    }
    let sat = [BLACK, WHITE, RED, [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [1.0, 1.0, 0.0], [1.0, 0.0, 1.0]];
    for acc in sat {
        for key in sat {
            for ka in [1.0f32, 0.0] {
                for under in [BLACK, RED] {
                    out.push(Look { acc, key: [key[0], key[1], key[2], ka], under });
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, Copy)]
struct Row {
    kind: u8,
    host: Host,
    intensity: f32,
    speed: f32,
    /// What `builtin_proof` says (luminance; its red figure is checked against `RED_TV_LIMIT` only when admitted).
    claimed: f32,
    admitted: bool,
    /// The worst luminance variation and the look that made it.
    tv: (f32, Look),
    /// The worst saturated-red variation and the look that made it.
    red: (f32, Look),
    /// The steepest luminance and saturated-red rates, per second of clock.
    peak: (f32, f32),
}

struct Sweep<'a> {
    hosts: &'a [Host],
    kinds: &'a [u8],
    intensities: &'a [f32],
    scales: &'a [f32],
    looks: Vec<Look>,
    grid: usize,
    seconds: usize,
}

impl Sweep<'_> {
    fn run(&self, speeds: impl Fn(u8, f32) -> Vec<f32>) -> Vec<Row> {
        let looks = &self.looks;
        let mut jobs = Vec::new();
        for &kind in self.kinds {
            for &intensity in self.intensities {
                for speed in speeds(kind, intensity) {
                    for &host in self.hosts {
                        jobs.push((kind, intensity, speed, host));
                    }
                }
            }
        }
        // One thread per job: the sweep is CPU-bound and the jobs share nothing.
        std::thread::scope(|sc| {
            let handles: Vec<_> = jobs
                .iter()
                .map(|&(kind, intensity, speed, host)| {
                    sc.spawn(move || {
                        let none = (0.0f32, looks[0]);
                        let (claimed, admitted) = claimed(kind, speed, intensity);
                        let mut row = Row { kind, host, intensity, speed, claimed, admitted, tv: none, red: none, peak: (0.0, 0.0) };
                        for &scale in self.scales {
                            // Energy is read by inkDiffusion only.
                            for &energy in if kind == 3 { &[0.0f32, 1.0][..] } else { &[1.0f32][..] } {
                                let s = Setting { kind, opacity: 1.0, speed, intensity, scale, energy };
                                for look in looks {
                                    let m = measure(host, &s, look, self.grid, self.seconds);
                                    if m.tv > row.tv.0 {
                                        row.tv = (m.tv, *look);
                                    }
                                    if m.red_tv > row.red.0 {
                                        row.red = (m.red_tv, *look);
                                    }
                                    row.peak = (row.peak.0.max(m.peak), row.peak.1.max(m.red_peak));
                                }
                            }
                        }
                        row
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("sweep thread")).collect()
        })
    }
}

/// `builtin_proof`'s luminance figure (its `TooFast` carries it, or the red one when that is what refused), and
/// whether it admits the shader. Judged after the encoder's q8 rounding, at opacity 1 (what the builder writes).
fn claimed(kind: u8, speed: f32, intensity: f32) -> (f32, bool) {
    match builtin_proof(kind, 1.0, q8(speed), q8(intensity), 1.0) {
        Ok(p) => (p.tv_per_s, true),
        Err(ShaderRefusal::TooFast { tv, .. }) => (tv, false),
        Err(e) => panic!("kind {kind}: {e}"),
    }
}

fn q8(v: f32) -> f32 {
    (v.clamp(0.0, 64.0) * 256.0).round() / 256.0
}

/// The fastest q8 speed `builtin_proof` admits for this kind and intensity (what `theme_json_to_mew` writes), at most
/// the slider maximum.
fn proven_speed(kind: u8, intensity: f32) -> f32 {
    let mut steps = 2.5f32 * 256.0;
    while steps > 1.0 && builtin_proof(kind, 1.0, steps / 256.0, q8(intensity), 1.0).is_err() {
        steps -= 1.0;
    }
    steps / 256.0
}

fn print(rows: &[Row]) {
    println!("kind host     k      speed   claimed  ok    lum     red     lum look ; red look");
    for r in rows {
        println!(
            "{}    {:<8} {:<6} {:<7.4} {:<8.3} {:<5} {:<7.3} {:<7.3} {:?}/{:?}/{:?} ; {:?}/{:?}/{:?}",
            r.kind, format!("{:?}", r.host), r.intensity, r.speed, r.claimed, r.admitted, r.tv.0, r.red.0,
            r.tv.1.acc, r.tv.1.key, r.tv.1.under, r.red.1.acc, r.red.1.key, r.red.1.under
        );
    }
}

/// Derives the rates `builtin_proof` books: per kind and intensity, the most luminance and saturated-red variation a
/// unit of `t` (clock × speed) any host reaches, at a slow speed (a one-second window then spans a tenth of a unit, so
/// what it sees is the steepest rate, not an average over a swing). `--ignored --nocapture` prints the table.
#[test]
#[ignore = "derives the table in shader_proof.rs (a few minutes in release)"]
fn derive_builtin_rates() {
    let speed = 0.1;
    // inkDiffusion's rate is set by the value-noise cells a pixel passes through, and a scale of 1 shows only a few of
    // them: 16 and 40 put hundreds under the lattice. The sine kernels' rows (from scale 1 alone) stay within
    // `BUILTIN_MARGIN` of what these scales add.
    let sweep = Sweep { hosts: &HOSTS, kinds: &[1, 2, 3, 4, 5], intensities: &BUILTIN_K, scales: &[1.0, 16.0, 40.0], looks: looks(0.2), grid: 20, seconds: 6 };
    let rows = sweep.run(|_, _| vec![speed]);
    let per_unit: Vec<Row> = rows.iter().map(|r| Row { tv: (r.tv.0 / speed, r.tv.1), red: (r.red.0 / speed, r.red.1), peak: (r.peak.0 / speed, r.peak.1 / speed), ..*r }).collect();
    print(&per_unit);
    for kind in 1..=5u8 {
        for host in HOSTS {
            let (mut lum, mut red) = (Vec::new(), Vec::new());
            for k in BUILTIN_K {
                let r = per_unit.iter().find(|r| r.kind == kind && r.intensity == k && r.host == host).expect("row");
                lum.push(r.peak.0);
                red.push(r.peak.1);
            }
            println!("kind {kind} {host:?} peak lum {lum:.3?}\nkind {kind} {host:?} peak red {red:.3?}");
        }
    }
}

/// Every kind at intensities on and between the table's points, at the speed the gate now admits for it (what
/// `theme_json_to_mew` writes), at 0.1, at the schema default 1.0 and at the slider maximum 2.5, at the scale
/// extremes, with a lattice of looks coarser than and offset from the one that made the table: the measured luminance
/// variation in any second never exceeds what `builtin_proof` claims, and an admitted setting stays under `TV_LIMIT`
/// and keeps a saturated-red swing under `RED_TV_LIMIT`. `--ignored --nocapture` prints the table.
#[test]
#[ignore = "a sweep of every host x kind x look (minutes in release); the fast test below covers the worst looks"]
fn the_proof_covers_every_host_kernel_sweep() {
    let sweep = Sweep {
        hosts: &HOSTS,
        kinds: &[1, 2, 3, 4, 5],
        intensities: &[0.0, 0.6, 0.9, 1.0, 1.1, 1.4, 1.5, 1.75, 2.5, 3.5, 4.0],
        scales: &[0.4, 2.5],
        looks: looks(0.25),
        grid: 17,
        seconds: 3,
    };
    let rows = sweep.run(|kind, k| vec![proven_speed(kind, k), 0.1, 1.0, 2.5]);
    print(&rows);
    let bad: Vec<String> = rows.iter().filter_map(over).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The looks that made each kind's worst case in the sweeps (`derive_builtin_rates`), at the speed the gate admits
/// for the schema default and maximum intensity, on every host: fast enough for every `cargo test`.
#[test]
fn the_worst_looks_stay_under_what_the_proof_claims() {
    let o = |acc: [f32; 3], key: [f32; 4], under: [f32; 3]| Look { acc, key, under };
    let looks = vec![
        o(BLACK, [1.0, 1.0, 1.0, 1.0], BLACK),
        o(WHITE, [0.0, 0.0, 0.0, 0.0], BLACK),
        o(BLACK, [0.0, 0.0, 0.0, 0.0], WHITE),
        o(WHITE, [0.0, 0.0, 0.0, 1.0], BLACK),
        o([0.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0], BLACK),
        o(RED, [0.0, 0.0, 0.0, 0.0], BLACK),
        o(RED, [0.0, 1.0, 1.0, 1.0], BLACK),
        o([0.75; 3], [1.0, 1.0, 1.0, 1.0], BLACK),
        o([0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 1.0], BLACK),
    ];
    let sweep = Sweep { hosts: &HOSTS, kinds: &[1, 2, 3, 4, 5], intensities: &[1.0, 1.5], scales: &[1.0], looks, grid: 7, seconds: 2 };
    let rows = sweep.run(|kind, k| vec![proven_speed(kind, k)]);
    let bad: Vec<String> = rows.iter().filter_map(over).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    // The speeds are those of a moving shader, not a refusal in disguise.
    for r in &rows {
        assert!(r.admitted && r.speed > 0.05, "{r:?}");
    }
}

#[test]
fn the_table_rises_with_intensity_and_stops_at_its_end() {
    // A running maximum: the next point up bounds every intensity between two.
    for kind in 1..=5u8 {
        let at = |k: f32, s: f32| claimed(kind, s, k).0;
        for w in BUILTIN_K.windows(2) {
            assert!(at(w[0], 0.01) <= at(w[1], 0.01), "kind {kind} between {w:?}");
        }
        // Between two points the next one up is booked.
        let drift = |k: f32| builtin_proof(kind, 1.0, 0.01, k, 1.0).expect("slow is admitted").drift_per_s;
        assert_eq!(drift(1.1), drift(1.25), "kind {kind}");
        let past = builtin_proof(kind, 1.0, 0.01, BUILTIN_K[BUILTIN_K.len() - 1] + 1.0 / 256.0, 1.0);
        assert!(matches!(past, Err(ShaderRefusal::Unprovable(ref why)) if why.contains("intensity")), "kind {kind}: {past:?}");
    }
    // filmRelief moves (both hosts' sheen): it is a clock shader, though its grain stands still.
    let film = builtin_proof(4, 1.0, 0.1, 1.0, 1.0).expect("slow filmRelief is admitted");
    assert!(film.uses_clock && film.sweeps_per_s == 0.0, "{film:?}");
}

fn over(r: &Row) -> Option<String> {
    let what = format!("kind {} {:?} intensity {} speed {}", r.kind, r.host, r.intensity, r.speed);
    if r.tv.0 > r.claimed + 1e-3 {
        return Some(format!("{what}: luminance varies {} a second, over the {} builtin_proof claims", r.tv.0, r.claimed));
    }
    if r.admitted && r.tv.0 > TV_LIMIT {
        return Some(format!("{what}: admitted, luminance varies {} a second, over {TV_LIMIT}", r.tv.0));
    }
    (r.admitted && r.red.0 > RED_TV_LIMIT).then(|| format!("{what}: admitted, saturated red varies {} a second, over {RED_TV_LIMIT}", r.red.0))
}
