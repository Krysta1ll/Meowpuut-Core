//! `#[ignore]` developer tool: plays the built-in carts from a script of taps and writes frames
//! (PNG, shaders included) and their synth sounds (WAV) to `MEW_PREVIEW_DIR`.

use std::fs;
use std::path::Path;

use meowpuut_kdl::raster::{encode_rgba_png, Rasterizer};
use meowpuut_script::drawlist::{FrameState, HEADER_LEN};
use meowpuut_script::host::HostId;
use meowpuut_script::mbc::ext::FxEntry;
use meowpuut_script::mbc::fx::{synthesize_pcm, FX_SAMPLE_RATE};
use meowpuut_script::mbc::{Policy, Vm, VmEvent};
use meowpuut_script::shade::{shader_def_op, Target};
use meowpuut_script::{compile_mbc_cart, ParamOverrides};

const BUBBLE: &str = include_str!("../../meowpuut-script/presets/canvas/bubble_wrap.meow");
const FLAPPY: &str = include_str!("../../meowpuut-script/presets/canvas/flappy_cat.meow");

struct Cart {
    name: &'static str,
    vm: Vm,
    defs: Vec<u8>,
    def_count: u16,
}

impl Cart {
    fn new(name: &'static str, src: &str, dark: bool, size: (f64, f64), seed: u64) -> Self {
        let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
        let (module, cart, shaders) =
            compile_mbc_cart(src, &policy, &ParamOverrides::default()).unwrap_or_else(|r| panic!("{}", r.render(src))).value;
        for s in &shaders {
            println!("{name} {}: msl {} agsl {} glsl {}", s.function, s.msl.len(), s.agsl.len(), s.glsl.len());
        }
        let mut vm = Vm::new(&module, &policy, seed).expect("vm");
        let mut env = vm.env().clone();
        env.scheme = u8::from(dark).into();
        (env.box_w, env.box_h) = size;
        env.rate = f64::from(cart.rate.unwrap_or(30));
        vm.set_env(env).expect("env");
        let defs = shaders.iter().enumerate().flat_map(|(i, s)| shader_def_op(i as u16, Target::Glsl, 255, 0, &s.glsl)).collect();
        let mut cart = Self { name, vm, defs, def_count: shaders.len() as u16 };
        cart.step(VmEvent::Start);
        cart
    }

    fn step(&mut self, ev: VmEvent) {
        let out = self.vm.step(ev).unwrap_or_else(|t| panic!("{}: {t:?}", self.name));
        let _ = out;
    }

    fn ticks(&mut self, n: usize) {
        (0..n).for_each(|_| self.step(VmEvent::Tick));
    }

    fn touch(&mut self, id: u8, phase: u8, x: f64, y: f64) {
        self.step(VmEvent::Touch { id, phase, x, y });
    }

    /// 紙箱跳跳: whether the cat is below the middle of the gap ahead (state slots in declaration order).
    fn low(&self) -> bool {
        let s = self.vm.state();
        let ahead = (0..s[18] as usize).map(|i| &s[19 + i * 7..]).find(|p| p[0] + 48.0 > 74.0);
        s[1] > ahead.map_or(80.0, |p| p[1] - 40.0) + 10.0
    }

    fn shot(&mut self, dir: &Path, name: &str, scale: f32) {
        let view = self.vm.render_view(0).unwrap_or_else(|t| panic!("{name}: {t:?}"));
        assert!(!view.dropped_ops && !view.dropped_area, "{name}: over the view budget");
        let mut mdl = view.mdl.to_vec();
        let ops = mdl.split_off(HEADER_LEN);
        mdl.extend_from_slice(&self.defs);
        mdl.extend_from_slice(&ops);
        let count = u16::from_le_bytes([mdl[6], mdl[7]]) + self.def_count;
        mdl[6..8].copy_from_slice(&count.to_le_bytes());
        let bytes = mdl.len() as u32;
        mdl[8..12].copy_from_slice(&bytes.to_le_bytes());
        let env = self.vm.env();
        let mut raster = Rasterizer::new(env.box_w as f32, env.box_h as f32, scale, None);
        raster.dark = env.scheme == 1;
        raster.set_program_sprites(&self.vm.module().ext.sprites, &env.kit_colors);
        raster.replay(&mdl, &FrameState::default()).expect("raster");
        let (w, h) = (raster.width_px, raster.height_px);
        let rgba = raster.into_rgba8();
        fs::write(dir.join(format!("{name}.png")), encode_rgba_png(w, h, &rgba).expect("png")).expect("write");
    }

    fn sounds(&self, dir: &Path) {
        for (i, entry) in self.vm.module().ext.fx_table.iter().enumerate() {
            let FxEntry::Synth(patch) = entry else { continue };
            let pcm = synthesize_pcm(patch, 0);
            let bytes = (pcm.len() * 2) as u32;
            let mut wav = Vec::from(*b"RIFF");
            wav.extend_from_slice(&(36 + bytes).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
            wav.extend_from_slice(&FX_SAMPLE_RATE.to_le_bytes());
            wav.extend_from_slice(&(FX_SAMPLE_RATE * 2).to_le_bytes());
            wav.extend_from_slice(b"\x02\0\x10\0data");
            wav.extend_from_slice(&bytes.to_le_bytes());
            pcm.iter().for_each(|s| wav.extend_from_slice(&s.to_le_bytes()));
            fs::write(dir.join(format!("{}-fx{i}.wav", self.name)), wav).expect("write");
        }
    }
}

#[test]
#[ignore = "writes preview files"]
fn bubble_wrap() {
    let dir = std::env::var("MEW_PREVIEW_DIR").expect("MEW_PREVIEW_DIR");
    let dir = Path::new(&dir);
    for (seed, dark) in [(1, false), (4, false), (3, true)] {
        let mut c = Cart::new("bubble", BUBBLE, dark, (320.0, 176.0), seed);
        for (x, y) in [(70.0, 50.0), (118.0, 56.0), (160.0, 88.0), (97.0, 122.0), (230.0, 50.0), (250.0, 120.0)] {
            c.touch(0, 0, x, y);
            c.ticks(8);
            c.touch(0, 2, x, y);
        }
        c.ticks(12);
        c.touch(0, 0, 196.0, 92.0);
        c.ticks(3);
        c.shot(dir, &format!("bubble-{seed}-{}", if dark { "dark" } else { "light" }), 3.0);
        c.sounds(dir);
    }
}

#[test]
#[ignore = "writes preview files"]
fn box_hop() {
    let dir = std::env::var("MEW_PREVIEW_DIR").expect("MEW_PREVIEW_DIR");
    let dir = Path::new(&dir);
    std::thread::scope(|scope| {
        for (name, dark, size) in [("day", false, (390.0, 210.0)), ("night", true, (390.0, 210.0)), ("low", false, (720.0, 160.0))] {
            scope.spawn(move || {
                let mut c = Cart::new("hop", FLAPPY, dark, size, 7);
                c.ticks(30);
                c.shot(dir, &format!("hop-{name}-ready"), 2.0);
                c.touch(0, 0, 100.0, 100.0);
                for frame in 1..=3300 {
                    if c.low() {
                        c.touch(0, 2, 100.0, 100.0);
                        c.touch(0, 0, 100.0, 100.0);
                    }
                    c.ticks(1);
                    if [200, 520, 1000, 1600, 2300, 3100].contains(&frame) {
                        c.shot(dir, &format!("hop-{name}-{frame}"), 2.0);
                    }
                }
                println!("{name}: {} parcels, day {}", c.vm.state()[3], c.vm.state()[17]);
                c.ticks(80);
                c.shot(dir, &format!("hop-{name}-bump"), 2.0);
                c.sounds(dir);
            });
        }
    });
}

/// The keyboard menu's pictures of the two games, light and dark: a poster cannot carry a game's shaders.
#[test]
#[ignore = "writes preview files"]
fn menu() {
    let dir = std::env::var("MEW_PREVIEW_DIR").expect("MEW_PREVIEW_DIR");
    let dir = Path::new(&dir);
    for dark in [false, true] {
        let look = if dark { "dark" } else { "light" };
        let mut c = Cart::new("bubble", BUBBLE, dark, (216.0, 108.0), if dark { 3 } else { 1 });
        for (x, y) in [(66.0, 36.0), (130.0, 74.0), (150.0, 36.0)] {
            c.touch(0, 0, x, y);
            c.ticks(16);
            c.touch(0, 2, x, y);
        }
        c.ticks(12);
        c.shot(dir, &format!("menu-bubble_wrap-{look}"), 3.0);

        let mut c = Cart::new("hop", FLAPPY, dark, (320.0, 160.0), 7);
        c.touch(0, 0, 100.0, 80.0);
        for _ in 0..230 {
            if c.low() {
                c.touch(0, 2, 100.0, 80.0);
                c.touch(0, 0, 100.0, 80.0);
            }
            c.ticks(1);
        }
        c.shot(dir, &format!("menu-flappy_cat-{look}"), 2.0);
    }
}
