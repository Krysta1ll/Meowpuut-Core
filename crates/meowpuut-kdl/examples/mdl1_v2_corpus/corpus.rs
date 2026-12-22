//! The MDL1 v2 conformance corpus every replayer is judged against (`CANVAS.md` §8.6–§8.12,
//! `LANGUAGE.md` §16.4b): draw lists from Core's encoder and VM, the reference raster's PNG of
//! each, the texture inputs, `index.json`, and the VM vectors (`crate::vectors`).

use std::collections::BTreeSet;
use std::path::PathBuf;

use meowpuut_kdl::raster::{ParticleTexture, Rasterizer};
use meowpuut_script::check::save::sha256;
use meowpuut_script::host::pixel_id;
use meowpuut_script::drawlist::*;
use meowpuut_script::mbc::{SpriteDef, VmEvent};
use meowpuut_script::text::{measure_text, InputSpan, Overflow, TEXT_BOX_SIZE_MAX_TEXT_HOST};
use serde_json::{json, Value};

use crate::vectors;

/// `(path relative to the corpus root, bytes)`, in generation order.
pub type Files = Vec<(String, Vec<u8>)>;

pub fn default_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Tests/mdl1-v2")
}

pub fn generate() -> Files {
    let mut c = Corpus::default();
    g06(&mut c);
    g07(&mut c);
    g08(&mut c);
    g09(&mut c);
    g10(&mut c);
    sprites(&mut c);
    let vectors = vectors::generate(&mut c.files);
    c.finish(vectors)
}

pub fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().expect("png header");
    writer.write_image_data(rgba).expect("png data");
    writer.finish().expect("png finish");
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// FNV-1a 64 as written in the corpus (`"0x…"`, 16 hex digits).
pub fn fnv(bytes: impl IntoIterator<Item = u8>) -> String {
    let h = bytes.into_iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("0x{h:016x}")
}

enum Gate {
    /// Each listed PNG pixel `[x, y]` within 1 per channel.
    Swatch(Vec<[u32; 2]>),
    Ssim,
}

/// A texture input (straight-alpha sRGB `RGBA8`, stored as PNG). `IMAGE_DEF.sha256` is its
/// `img:` id, [`pixel_id`] of the decoded pixels (`LANGUAGE.md` §9.5), never of the container.
struct Texture {
    name: &'static str,
    w: u32,
    h: u32,
    rgba: Vec<u8>,
    png: Vec<u8>,
}

impl Texture {
    fn new(name: &'static str, w: u32, h: u32, rgba: Vec<u8>) -> Self {
        let png = png(w, h, &rgba);
        Self { name, w, h, rgba, png }
    }

    fn sha256(&self) -> [u8; 32] {
        pixel_id(self.w as u16, self.h as u16, &self.rgba)
    }

    fn path(&self) -> String {
        format!("textures/{}.png", self.name)
    }
}

/// A cart's sprite table resolved under one kit (`mpl_vm_set_env` kit_rgba, then `mpl_vm_sprite`).
struct SpriteKit<'a> {
    kit: &'static str,
    kit_rgba: [u32; 14],
    sprites: &'a [SpriteDef],
}

#[derive(Default)]
struct Corpus {
    files: Files,
    cases: Vec<Value>,
    textures: BTreeSet<&'static str>,
}

impl Corpus {
    /// Rasterises `mdl` at `scale` (frame state zero) and records `<row>/<name>.{mdl,png}`.
    /// `images` are the image slots the list's `IMAGE_DEF`s name.
    #[allow(clippy::too_many_arguments)]
    fn case(&mut self, row: &str, name: &str, mdl: Vec<u8>, scale: f32, images: &[(u16, &Texture)], gate: Gate, note: &str) {
        self.case_with(row, name, mdl, scale, images, None, gate, note);
    }

    /// [`Self::case`] plus the program's sprites under one kit (`SPRITE`, sprite particles): each
    /// resolved by `SpriteDef::write_rgba` (what `mpl_vm_sprite` returns) and written as a PNG.
    #[allow(clippy::too_many_arguments)]
    fn case_with(&mut self, row: &str, name: &str, mdl: Vec<u8>, scale: f32, images: &[(u16, &Texture)], sprites: Option<SpriteKit<'_>>, gate: Gate, note: &str) {
        let header = validate(&mdl, 1024 * 1024, u16::MAX).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let mut raster = Rasterizer::new(header.view_w(), header.view_h(), scale, None);
        let mut textures = Vec::new();
        for &(slot, t) in images {
            let texture = ParticleTexture { width: t.w, height: t.h, rgba: t.rgba.clone() };
            raster.set_particle_texture(ParticleShape::Image, slot, texture);
            if self.textures.insert(t.name) {
                self.files.push((t.path(), t.png.clone()));
            }
            textures.push(json!({ "slot": slot, "png": t.path(), "sha256": hex(&t.sha256()), "w": t.w, "h": t.h }));
        }
        let sprite_json = sprites.map(|sk| {
            let kit = crate::vectors::kit_colors(&sk.kit_rgba);
            raster.set_program_sprites(sk.sprites, &kit);
            let list: Vec<Value> = sk
                .sprites
                .iter()
                .enumerate()
                .map(|(idx, sp)| {
                    let mut rgba = vec![0; sp.rgba_len()];
                    sp.write_rgba(&kit, &mut rgba);
                    let path = format!("textures/{name}_s{idx}.png");
                    self.files.push((path.clone(), png(u32::from(sp.w), u32::from(sp.h), &rgba)));
                    json!({ "idx": idx, "png": path, "w": sp.w, "h": sp.h, "fnv1a64": fnv(rgba) })
                })
                .collect();
            json!({ "kit": sk.kit, "kit_rgba": sk.kit_rgba, "list": list })
        });
        raster.replay(&mdl, &FrameState::default()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let (w, h) = (raster.width_px, raster.height_px);
        let rgba = raster.into_rgba8();
        let (mdl_path, png_path) = (format!("{row}/{name}.mdl"), format!("{row}/{name}.png"));
        let mut entry = json!({
            "name": name,
            "row": row,
            "mdl": mdl_path,
            "png": png_path,
            "frame": { "w": header.view_w(), "h": header.view_h(), "scale": scale, "px": [w, h] },
            "textures": textures,
            "note": note,
        });
        if let Some(sprites) = sprite_json {
            entry["sprites"] = sprites;
        }
        match gate {
            Gate::Swatch(probes) => {
                entry["gate"] = json!("swatch");
                entry["probes"] = json!(probes);
            }
            Gate::Ssim => entry["gate"] = json!("ssim"),
        }
        self.files.push((mdl_path, mdl));
        self.files.push((png_path, png(w, h, &rgba)));
        self.cases.push(entry);
    }

    /// A list `mkd_validate` must refuse whole: no PNG, replayers have no drop branch.
    fn reject(&mut self, row: &str, name: &str, mdl: Vec<u8>, note: &str) {
        assert!(validate(&mdl, 1024 * 1024, u16::MAX).is_err(), "{name}: expected the validator to refuse it");
        let view = |at: usize| f32::from(u16::from_le_bytes([mdl[at], mdl[at + 1]])) / 8.0;
        let mdl_path = format!("{row}/{name}.mdl");
        self.cases.push(json!({
            "name": name, "row": row, "mdl": mdl_path, "png": null, "frame": { "w": view(12), "h": view(14) },
            "textures": [], "gate": "reject", "note": note,
        }));
        self.files.push((mdl_path, mdl));
    }

    fn finish(mut self, vectors: Vec<Value>) -> Files {
        let index = json!({
            "format": "mdl1-v2-corpus/1",
            "generator": "cargo run -p meowpuut-kdl --example mdl1_v2_corpus",
            "check": "cargo test -p meowpuut-kdl --test mdl1_v2_corpus (committed files == a fresh generation)",
            "oracle": "crates/meowpuut-kdl/src/raster.rs, the Rust reference raster: a test oracle only, never a device renderer",
            "rules": {
                "frame": "Replay each .mdl once with MKDFrameState zero (clock 0, no touches, no animation). frame.w/h are the list's view size in pt (MDL1 header), scale is px per pt, px the PNG size.",
                "pixels": "PNG = straight-alpha sRGB RGBA8. Compositing happens on premultiplied sRGB-encoded values (no linearisation: use a non-sRGB render target format), with BlendMode::composite (drawlist/mod.rs) for all 16 modes; colour ramps with mix_srgb (drawlist/anim.rs).",
                "aa": "Analytic coverage at pixel centres: cov = clamp(0.5 - signed_distance_px, 0, 1), one sample per pixel, the same rule as the v1 raster. Particles: circle = disc of radius size/2, square = axis-aligned box in the current transform.",
                "paths": "PATH_EX: curves flattened to 0.25 device px (uniform steps bounded by the second difference). Fill: winding of the flattened subpaths (each implicitly closed) by fill_rule. Stroke: the union of one quad per segment, a join per vertex (miter while 1/cos(turn/2) <= miter_limit, else bevel; round = disc) and a cap per open end (square extends w/2; round = disc), in local units then transformed (non-uniform scale gives an elliptical pen). Dashes start with on at each subpath's first point, run through the closing segment, every dash capped. Coverage = area of the union per pixel (16 sub-scanlines, exact along x). Gradient t over the bounding box of the op's points (control points included), as FLAG_LINEAR_GRAD on shapes.",
                "images": "IMAGE: src rectangle (u0, v0, u1, v1) fitted into the box (fill stretch; contain / cover uniform scale of the src rectangle's pixel size, centred), clipped to the box rounded by radius (contain also to the fitted image), times alpha and the scope alpha. A slot with no texture, or one whose size differs from IMAGE_DEF, draws #808080 over the rounded box.",
                "text": "TEXT_BOX: lines are the payload's line_start slices, never re-broken. Lines stack by line_h from the box top; valign shifts the block by 0 / (h - n*line_h)/2 / h - n*line_h. Each glyph cell is advance x size (advance = mkd_text_width's table x size), centred in its line (top = line top + (line_h - size)/2), baseline 0.75*size below the cell top. Trailing spaces and \\n hang; align places the rest (left, centre, right of w); justify uses text::justify_line_positions (slack shared by spaces and CJK gaps, a paragraph's last line left). A glyph takes the last span covering its first byte, else the op's colour and weight. Glyph shapes follow the v1 asset-free TEXT path: the MPGT (Cubic 11) glyph stretched over its cell, bold when weight >= 2, family 4 (pixel) stamps the pixel atlas; a character the MPGT table lacks (it holds the keyboard's set, not all CJK) draws a hollow box (tofu): x inset 0.1*advance, y from 0.08*size to 0.92*size of the cell, stroke 0.07*size. No system font is read, so goldens are identical on every machine. Italic shears x by 0.2 per unit above the baseline. Underline / strike: one bar per run of consecutive glyphs sharing the bit and colour, from the run's first pen to its last glyph's advance, 0.07*size thick, centred 0.11*size below / 0.25*size above the baseline. A replayer setting platform faces matches pens, baselines, bars and colours, not glyph interiors.",
                "textures": "IMAGE_DEF.sha256 = the texture's img: id, host::images::pixel_id = SHA-256(MEWIMG1\\0 | w u16le | h u16le | straight RGBA8 rows) of the decoded PNG listed in the case (textures[].sha256), the same id mpl_vm_image_encode returns. Image particles and IMAGE sample bilinear on premultiplied texels (clamp to edge, texel centres at +0.5) (IMAGE nearest when sampling = 1); particles are modulated by the premultiplied ramp colour. A slot without a texture draws neutral grey #808080 (L§9.5).",
                "sprites": "SPRITE and sprite particles name the cart's own sprite table (MBC1 ext_table, L§9.4). A case's sprites.list[i] is mpl_vm_sprite(vm, i) after mpl_vm_set_env with sprites.kit_rgba (straight-alpha RGBA8, also as PNG; transparent cells 0,0,0,0); the program is the source of vectors/sprite_table.json (SPRITE row) or its particle twin. SPRITE: centred on (cx, cy), w*scale x h*scale units, flipX mirrors u, rot radians (y down, positive turns clockwise on screen) about the centre; a pixel whose centre maps inside the rectangle takes texel (floor(u*w), floor(v*h)) — nearest, hard edges, no coverage AA — premultiplied, times the scope alpha. A SPRITE index without an uploaded texture draws nothing. Sprite particles: the texture fitted into the particle square, nearest, modulated by the premultiplied ramp colour (as image particles).",
                "gate": "swatch: every probe pixel within 1 per channel. ssim: SSIM >= 0.99 over the whole image and per region. reject: mkd_validate refuses the bytes; no PNG.",
                "vectors": "Replay each vectors/*.json once through the platform binding, ops in order. create = mpl_vm_create(program.source, program.host, program.caps_mask, seed) (a later create destroys the previous VM; after P1 caps_mask may be UINT32_MAX, Core clamps to the host profile); step = one MPLVmEvent per call; repeat n = the same call n times, expect = the last result; set_env = env_base overlaid with the op's patch. Every expect field must match exactly: rc, status, save_dirty, fuel_used, sfx/haptic arrays, wake_at_tick, len, blob_hex, slots, drained events; fnv1a64 = FNV-1a 64 of the MDL1 bytes (render_view) or of the samples' little-endian bytes (synth_pcm, mixer_render's out); mixer vectors carry a pcm table their starts index (see g16_mixer's note). `calls` names the C and JNI function of each op; rust_only keys have no C accessor.",
            },
            "cases": self.cases,
            "vectors": vectors,
        });
        let mut text = serde_json::to_string_pretty(&index).expect("index json");
        text.push('\n');
        self.files.push(("index.json".into(), text.into_bytes()));
        self.files
    }
}

const STROBE_SEED: u64 = 9;

/// `cap_g06_blend.rs` strobe programs: (tick, `MDL1` after that tick, flash clamped).
fn strobe_frames(src: &str, ticks: u32) -> Vec<(u32, Vec<u8>, bool)> {
    let mut vm = vectors::canvas_vm(src, STROBE_SEED);
    (1..=ticks)
        .map(|t| {
            vm.step(VmEvent::Tick).expect("strobe tick");
            let out = vm.render_view(0).expect("strobe view");
            (t, out.mdl.to_vec(), out.flash_clamped)
        })
        .collect()
}

/// G-06: the 16-mode swatches (`blend_golden.rs`) over an opaque and a translucent destination,
/// and the flicker limiter's strobe cases (`cap_g06_blend.rs`) as the VM emits them.
fn g06(c: &mut Corpus) {
    const SRC: u32 = 0x99CC_40CC;
    for (name, dst, note) in [
        ("g06_swatch_opaque", 0x6633_CCFF, "16 swatches left to right in BlendMode::ALL order (0 normal, 1 clear, 2 add, 3 erase, … 13 difference, 14 exclusion, 15 mask), src #99CC40CC over opaque #6633CCFF"),
        ("g06_swatch_translucent", 0x6633_CC80, "the same 16 swatches over a translucent destination #6633CC80 (alpha-weighted terms of each formula)"),
    ] {
        let mut enc = Encoder::new(128.0, 8.0, BudgetCfg::KEYBOARD_THEME);
        assert!(enc.clear(dst));
        for (i, mode) in BlendMode::ALL.iter().enumerate() {
            assert!(enc.push() && enc.blend_mode(*mode));
            assert!(enc.rect(i as f32 * 8.0, 0.0, 8.0, 8.0, SRC, FillOpts::default()) && enc.pop());
        }
        let probes = (0..16).map(|i| [i * 8 + 4, 4]).collect();
        c.case("G-06", name, enc.finish(), 1.0, &[], Gate::Swatch(probes), note);
    }

    let difference = strobe_frames(DIFFERENCE_STROBE, 20);
    let on = difference.iter().find(|(t, _, clamped)| t % 2 == 1 && !clamped).expect("an unclamped strobe frame");
    let clamped = difference.iter().find(|f| f.2).expect("the limiter clamps the difference strobe");
    for ((t, mdl, _), name, what) in [
        (on, "g06_difference_strobe_on", "difference composites white over white to black (not clamped yet)"),
        (clamped, "g06_difference_strobe_clamped", "the flicker limiter rewrote this frame so it stays bright"),
    ] {
        let note = format!("cap_g06_blend.rs difference strobe, VM seed {STROBE_SEED}, view after tick {t}: {what}");
        c.case("G-06", name, mdl.clone(), 2.0, &[], Gate::Ssim, &note);
    }
    for (src, name, what) in [
        (ADD_STROBE, "g06_add_strobe_clamped", "add strobe over black"),
        (CLEAR_SCOPE_STROBE, "g06_clear_scope_clamped", "one blend(\"clear\") scope with two red rects; the downgrade neutralises both"),
    ] {
        let (t, mdl, _) = strobe_frames(src, 20).into_iter().find(|f| f.2).expect("the limiter clamps the strobe");
        let note = format!("cap_g06_blend.rs {what}, VM seed {STROBE_SEED}, first clamped view (after tick {t})");
        c.case("G-06", name, mdl, 2.0, &[], Gate::Ssim, &note);
    }
}

/// G-07: one `PARTICLES` op per shape (`particles_golden.rs`), plus an `add` op under a
/// rotated, scaled and clipped scope. The sprite shape is in [`sprites`] (sprite table, abi item 11).
fn g07(c: &mut Corpus) {
    const COLOR0: u32 = 0xFF80_20FF;
    const COLOR1: u32 = 0x2040_E0FF;
    let mut checker = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            let v = if (x + y) % 2 == 0 { 255 } else { 128 };
            checker.extend_from_slice(&[v, v, v, if x == 3 && y == 0 { 0 } else { 255 }]);
        }
    }
    let tex = Texture::new("g07_checker4", 4, 4, checker);
    let pool: Vec<Particle> =
        (0..5).map(|i| Particle { x: 10.0 + 18.0 * i as f32, y: 16.0, size: 8.0, t: i as f32 / 4.0 }).collect();
    for (name, shape) in [
        ("g07_particles_circle", ParticleShape::Circle),
        ("g07_particles_square", ParticleShape::Square),
        ("g07_particles_image", ParticleShape::Image),
    ] {
        let mut enc = Encoder::new(96.0, 32.0, BudgetCfg::KEYBOARD_THEME);
        assert!(enc.clear(0x1010_18FF));
        let images: &[(u16, &Texture)] = if shape == ParticleShape::Image { &[(0, &tex)] } else { &[] };
        for &(slot, t) in images {
            assert!(enc.image_def(slot, t.w as u16, t.h as u16, t.sha256()));
        }
        assert!(enc.particles(shape, 0, Some(BlendMode::SrcOver), COLOR0, COLOR1, &pool));
        let note = "5 particles size 8 at x = 10 + 18 i, t = i / 4: colour mix_srgb(#FF8020, #2040E0, t); image = 4x4 checker (top-right texel transparent) in slot 0";
        c.case("G-07", name, enc.finish(), 3.0, images, Gate::Ssim, note);
    }

    let mut enc = Encoder::new(96.0, 32.0, BudgetCfg::KEYBOARD_THEME);
    assert!(enc.clear(0x1010_18FF));
    assert!(enc.push() && enc.clip(4.0, 2.0, 80.0, 28.0));
    assert!(enc.translate(48.0, 16.0) && enc.rotate(0.5) && enc.scale(1.5, 1.0) && enc.translate(-48.0, -16.0));
    assert!(enc.blend_mode(BlendMode::Multiply));
    let crowd: Vec<Particle> = (0..12)
        .map(|i| Particle { x: 20.0 + 5.0 * i as f32, y: 16.0 + ((i % 3) as f32 - 1.0) * 3.0, size: 8.0, t: i as f32 / 11.0 })
        .collect();
    assert!(enc.particles(ParticleShape::Circle, 0, Some(BlendMode::PlusLighter), COLOR0, COLOR1, &crowd) && enc.pop());
    let note = "12 overlapping circles (size 8, the largest a 96x32 view allows) with the op's own blend \"add\" inside a multiply scope (the op's blend wins), under translate/rotate 0.5/scale(1.5, 1) and clip (4, 2, 80, 28)";
    c.case("G-07", "g07_particles_add_xform", enc.finish(), 3.0, &[], Gate::Ssim, note);
}

const DIFFERENCE_STROBE: &str = r#"@meow 8.0 for keyboard.canvas
state {
  f: num = 0
}
on tick {
  state.f += 1
}
view {
  draw.clear(rgb(1, 1, 1))
  if mod(state.f, 2) >= 1 {
    draw.push()
    draw.blend("difference")
    draw.rect(0, 0, 320, 160, rgb(1, 1, 1))
    draw.pop()
  }
  draw.rect(state.f * 2, 10, 8, 8, rgb(0.5, 0.5, 0.5))
}
"#;

const ADD_STROBE: &str = r#"@meow 8.0 for keyboard.canvas
state { f: num = 0 }
on tick { state.f += 1 }
view {
  draw.clear(rgb(0, 0, 0))
  if mod(state.f, 2) >= 1 {
    draw.push()
    draw.blend("add")
    draw.rect(0, 0, 320, 160, rgb(1, 1, 1))
    draw.pop()
  }
}
"#;

const CLEAR_SCOPE_STROBE: &str = r#"@meow 8.0 for keyboard.canvas
state { f: num = 0 }
on tick { state.f += 1 }
view {
  draw.clear(rgb(1, 1, 1))
  draw.rect(0, 0, 160, 160, rgb(0, 0, 0))
  if mod(state.f, 2) >= 1 {
    draw.push()
    draw.blend("clear")
    draw.rect(0, 0, 160, 160, rgb(1, 0, 0))
    draw.rect(160, 0, 160, 160, rgb(1, 0, 0))
    draw.pop()
  }
}
"#;

/// A `draw.path` body.
#[derive(Default)]
struct P {
    verbs: Vec<u8>,
    pts: Vec<(f32, f32)>,
}

impl P {
    fn m(mut self, x: f32, y: f32) -> Self {
        self.verbs.push(PATH_VERB_MOVE);
        self.pts.push((x, y));
        self
    }
    fn l(mut self, x: f32, y: f32) -> Self {
        self.verbs.push(PATH_VERB_LINE);
        self.pts.push((x, y));
        self
    }
    fn q(mut self, cx: f32, cy: f32, x: f32, y: f32) -> Self {
        self.verbs.push(PATH_VERB_QUAD);
        self.pts.extend([(cx, cy), (x, y)]);
        self
    }
    #[allow(clippy::too_many_arguments)]
    fn c(mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) -> Self {
        self.verbs.push(PATH_VERB_CUBIC);
        self.pts.extend([(ax, ay), (bx, by), (x, y)]);
        self
    }
    fn z(mut self) -> Self {
        self.verbs.push(PATH_VERB_CLOSE);
        self
    }
    fn star(self, cx: f32, cy: f32, r: f32) -> Self {
        let at = |k: f32| {
            let a = (-90.0 + 144.0 * k).to_radians();
            (cx + r * a.cos(), cy + r * a.sin())
        };
        let mut p = self.m(at(0.0).0, at(0.0).1);
        for k in 1..5 {
            p = p.l(at(k as f32).0, at(k as f32).1);
        }
        p.z()
    }
    /// A rectangle, clockwise on screen when `cw`.
    fn rect(self, x: f32, y: f32, w: f32, h: f32, cw: bool) -> Self {
        if cw {
            self.m(x, y).l(x + w, y).l(x + w, y + h).l(x, y + h).z()
        } else {
            self.m(x, y).l(x, y + h).l(x + w, y + h).l(x + w, y).z()
        }
    }
    fn draw(&self, enc: &mut Encoder, color: u32, opts: PathExOpts) {
        assert!(enc.path_ex(color, opts, &self.verbs, &self.pts), "path_ex refused");
    }
}

fn fill(rule: u8) -> PathExOpts {
    PathExOpts { fill_rule: rule, ..PathExOpts::default() }
}

fn stroke(width: f32, cap: u8, join: u8, miter: f32) -> PathExOpts {
    PathExOpts { stroke_width: width, cap, join, miter_limit: miter, ..PathExOpts::default() }
}

/// G-08 `PATH_EX` (`CANVAS.md` §8.9, `LANGUAGE.md` §16.4b point 1).
fn g08(c: &mut Corpus) {
    const INK: u32 = 0x2B2A28FF;
    let list = |w: f32, h: f32, draw: &dyn Fn(&mut Encoder)| {
        let mut enc = Encoder::new(w, h, BudgetCfg::KEYBOARD_THEME);
        assert!(enc.clear(0xF6F1E7FF));
        draw(&mut enc);
        enc.finish()
    };
    let (nonzero, evenodd) = (PATH_FILL_NONZERO, 1);

    let mdl = list(120.0, 60.0, &|e| {
        P::default().m(10.0, 10.0).l(40.0, 10.0).q(50.0, 25.0, 40.0, 40.0).c(30.0, 50.0, 20.0, 50.0, 10.0, 40.0).z().draw(e, 0xD9534FFF, fill(nonzero));
        P::default().m(60.0, 10.0).q(100.0, 8.0, 90.0, 50.0).l(62.0, 50.0).draw(e, 0x3B6FB6FF, fill(nonzero));
        P::default().m(95.0, 5.0).l(115.0, 30.0).l(95.0, 55.0).m(105.0, 5.0).l(85.0, 30.0).l(105.0, 55.0).draw(e, 0x40A06099, fill(nonzero));
    });
    c.case("G-08", "g08_verbs_fill", mdl, 3.0, &[], Gate::Ssim, "M/L/Q/C/Z filled nonzero; an open subpath fills as if closed; two opposite-winding subpaths in one op whose overlap cancels under nonzero (translucent green)");

    let mdl = list(160.0, 60.0, &|e| {
        P::default().star(30.0, 30.0, 26.0).draw(e, INK, fill(nonzero));
        P::default().star(90.0, 30.0, 26.0).draw(e, INK, fill(evenodd));
        P::default().m(125.0, 8.0).l(155.0, 52.0).l(155.0, 8.0).l(125.0, 52.0).z().draw(e, 0xC0504DFF, fill(evenodd));
    });
    c.case("G-08", "g08_fill_rules", mdl, 3.0, &[], Gate::Ssim, "self-intersecting pentagram nonzero (solid centre) and evenodd (hollow centre); a bow tie under evenodd");

    let mdl = list(200.0, 50.0, &|e| {
        for (i, (inner_cw, rule)) in [(true, nonzero), (true, evenodd), (false, nonzero), (false, evenodd)].into_iter().enumerate() {
            let x = 5.0 + 50.0 * i as f32;
            P::default().rect(x, 5.0, 40.0, 40.0, true).rect(x + 10.0, 15.0, 20.0, 20.0, inner_cw).draw(e, 0x3B6FB6FF, fill(rule));
        }
    });
    c.case("G-08", "g08_holes", mdl, 3.0, &[], Gate::Ssim, "outer square clockwise with an inner square: same direction nonzero (no hole), same direction evenodd (hole), opposite nonzero (hole), opposite evenodd (hole)");

    let mdl = list(150.0, 150.0, &|e| {
        for (row, cap) in [0u8, 1, 2].into_iter().enumerate() {
            for (col, join) in [0u8, 1, 2].into_iter().enumerate() {
                let (x, y) = (50.0 * col as f32, 50.0 * row as f32);
                P::default().m(x + 9.0, y + 40.0).l(x + 25.0, y + 11.0).l(x + 41.0, y + 40.0).draw(e, INK, stroke(7.0, cap, join, 4.0));
            }
        }
    });
    c.case("G-08", "g08_caps_joins", mdl, 2.0, &[], Gate::Ssim, "3x3 grid: rows cap butt / round / square, columns join miter (limit 4) / round / bevel; width 7");

    let mdl = list(150.0, 50.0, &|e| {
        for (i, limit) in [1.0f32, 5.0, 10.0].into_iter().enumerate() {
            let x = 50.0 * i as f32;
            P::default().m(x + 19.0, 44.0).l(x + 25.0, 10.0).l(x + 31.0, 44.0).draw(e, INK, stroke(5.0, 0, 0, limit));
        }
    });
    c.case("G-08", "g08_miter_limit", mdl, 2.0, &[], Gate::Ssim, "an acute join (miter ratio 1/cos(turn/2) = 5.75) under miter limit 1 and 5 (bevel) and 10 (miter)");

    let mdl = list(160.0, 90.0, &|e| {
        for (i, cap) in [0u8, 1, 2].into_iter().enumerate() {
            let y = 10.0 + 12.0 * i as f32;
            P::default().m(10.0, y).l(80.0, y).draw(e, INK, PathExOpts { dash: (8.0, 5.0), ..stroke(4.0, cap, 0, 4.0) });
        }
        P::default().rect(95.0, 6.0, 55.0, 30.0, true).draw(e, 0xC0504DFF, PathExOpts { dash: (6.0, 3.0), ..stroke(2.0, 0, 0, 4.0) });
        P::default().m(10.0, 80.0).q(60.0, 20.0, 150.0, 80.0).draw(e, 0x3B6FB6FF, PathExOpts { dash: (10.0, 4.0), ..stroke(3.0, 1, 1, 4.0) });
    });
    c.case("G-08", "g08_dashes", mdl, 2.0, &[], Gate::Ssim, "dash (on, off) starts with on at each subpath's first point and runs through the closing segment; each dash gets the cap: lines butt/round/square (8, 5), closed rect (6, 3), quad round (10, 4)");

    let mdl = list(160.0, 60.0, &|e| {
        let grad = |to: u32, angle: f32| PathExOpts { grad_to: Some((to, angle)), ..fill(nonzero) };
        P::default().m(8.0, 30.0).c(8.0, 0.0, 52.0, 0.0, 52.0, 30.0).c(52.0, 60.0, 8.0, 60.0, 8.0, 30.0).z().draw(e, 0xD9534FFF, grad(0x3B6FB6FF, 0.0));
        P::default().star(85.0, 30.0, 26.0).draw(e, 0xF0C040FF, grad(0x40A060FF, std::f32::consts::FRAC_PI_2));
        let stroke_grad = PathExOpts { grad_to: Some((0x3B6FB6FF, 0.8)), ..stroke(6.0, 1, 1, 4.0) };
        P::default().m(118.0, 50.0).l(130.0, 10.0).l(142.0, 50.0).l(154.0, 10.0).draw(e, 0xD9534FFF, stroke_grad);
    });
    c.case("G-08", "g08_gradient", mdl, 2.0, &[], Gate::Ssim, "two-colour linear gradient over the bounding box of the op's points (control points included): t = clamp((u - 0.5) cos a + (v - 0.5) sin a + 0.5), angle 0, pi/2, 0.8 on a stroke");

    let mdl = list(120.0, 80.0, &|e| {
        assert!(e.push() && e.clip(6.0, 6.0, 108.0, 68.0));
        assert!(e.translate(60.0, 40.0) && e.rotate(0.6) && e.scale(1.6, 0.8) && e.translate(-60.0, -40.0));
        P::default().m(30.0, 30.0).q(60.0, 5.0, 90.0, 30.0).l(90.0, 55.0).l(30.0, 55.0).z().draw(e, 0x3B6FB680, fill(nonzero));
        P::default().m(20.0, 60.0).l(45.0, 20.0).l(70.0, 60.0).l(95.0, 20.0).draw(e, INK, stroke(5.0, 1, 1, 4.0));
        assert!(e.pop());
    });
    c.case("G-08", "g08_xform", mdl, 3.0, &[], Gate::Ssim, "translate/rotate 0.6/scale(1.6, 0.8) and clip (6, 6, 108, 68): the stroke pen becomes an ellipse; flattening stays 0.25 device px");

    let mut vm = vectors::canvas_vm(G08_STRUCTURE, 1);
    let mdl = vm.render_view(0).expect("G-08 structure view").mdl.to_vec();
    c.case("G-08", "g08_vm_structure", mdl, 2.0, &[], Gate::Ssim, "g08_paths.rs golden program as the VM emits it: M/L/Q/C/Z nonzero, evenodd + gradient angle 0.5, butt/miter 2 dashed, round/round, square/bevel");

    let mut enc = Encoder::new(120.0, 60.0, BudgetCfg::KEYBOARD_THEME);
    P::default().m(10.0, 10.0).l(110.0, 50.0).draw(&mut enc, INK, stroke(3.0, 0, 0, 4.0));
    let mut mdl = enc.finish();
    // The first verb byte follows the 16-byte header, the op head and PATH_EX's 28 fixed bytes.
    assert_eq!(mdl[16 + 4 + 28], PATH_VERB_MOVE);
    mdl[16 + 4 + 28] = PATH_VERB_LINE;
    c.reject("G-08", "g08_first_verb_not_move", mdl, "a PATH_EX whose first verb is L: mkd_validate refuses the whole list (validate.rs PATH_EX check); the encoder and the VM never emit it (they drop the op with R-DRW-001), so a replayer has no drop branch");
}

const G08_STRUCTURE: &str = r#"@meow 8.0 for keyboard.canvas

view {
  draw.path(#FF0000FF, {fill: "nonzero"}) {
    path.move(10, 10)
    path.line(40, 10)
    path.quad(50, 25, 40, 40)
    path.cubic(30, 50, 20, 50, 10, 40)
    path.close()
  }
  draw.path(#00FF00FF, {fill: "evenodd", to: #0000FFFF, angle: 0.5}) {
    path.move(60, 10)
    path.line(90, 10)
    path.line(90, 40)
    path.close()
  }
  draw.path(#112233FF, {width: 3, cap: "butt", join: "miter", miter: 2, dash: vec2(6, 3)}) {
    path.move(10, 60)
    path.line(30, 60)
    path.line(30, 80)
  }
  draw.path(#112233FF, {width: 3, cap: "round", join: "round", dash: vec2(0, 0)}) {
    path.move(40, 60)
    path.line(60, 60)
    path.line(60, 80)
  }
  draw.path(#112233FF, {width: 3, cap: "square", join: "bevel", miter: 9}) {
    path.move(70, 60)
    path.line(90, 60)
    path.line(90, 80)
  }
}
"#;

/// 64x48 test photo: an r/g ramp, a white grid every 8 px, a red corner marker (top left) and a
/// transparent disc (radius 6 at 48, 32).
fn photo() -> Texture {
    let mut rgba = Vec::with_capacity(64 * 48 * 4);
    for y in 0..48u32 {
        for x in 0..64u32 {
            let px = if x < 8 && y < 8 {
                [230, 40, 40, 255]
            } else if x % 8 == 0 || y % 8 == 0 {
                [255, 255, 255, 255]
            } else {
                [(x * 255 / 63) as u8, (y * 255 / 47) as u8, 128, 255]
            };
            let hole = (x as f32 + 0.5 - 48.0).hypot(y as f32 + 0.5 - 32.0) < 6.0;
            rgba.extend_from_slice(&if hole { [0, 0, 0, 0] } else { px });
        }
    }
    Texture::new("g09_photo64x48", 64, 48, rgba)
}

/// 8x8 pixel art in four colours (magnified to compare linear and nearest).
fn pixel_art() -> Texture {
    const INK: [[u8; 4]; 4] = [[43, 42, 40, 255], [217, 83, 79, 255], [59, 111, 182, 255], [246, 241, 231, 255]];
    let mut rgba = Vec::with_capacity(8 * 8 * 4);
    for y in 0..8usize {
        for x in 0..8usize {
            rgba.extend_from_slice(&INK[(x / 2 + y) % 4]);
        }
    }
    Texture::new("g09_pixel8", 8, 8, rgba)
}

fn image(enc: &mut Encoder, slot: u16, fit: ImageFit, sampling: ImageSampling, rect: [f32; 4], src: [f32; 4], alpha: f32, radius: f32) {
    let [x, y, w, h] = rect;
    assert!(enc.image(slot, fit, sampling, x, y, w, h, src, alpha, radius), "image refused");
}

/// G-09 `IMAGE` / `IMAGE_DEF` (`CANVAS.md` §8.11, `LANGUAGE.md` §9.5, §16.4b point 3).
fn g09(c: &mut Corpus) {
    const FULL: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    let (photo, art) = (photo(), pixel_art());
    let begin = |w: f32, h: f32, defs: &[(u16, &Texture)]| {
        let mut enc = Encoder::new(w, h, BudgetCfg::KEYBOARD_THEME);
        assert!(enc.clear(0xF6F1E7FF));
        for &(slot, t) in defs {
            assert!(enc.image_def(slot, t.w as u16, t.h as u16, t.sha256()));
        }
        enc
    };

    let mut enc = begin(240.0, 56.0, &[(0, &photo)]);
    for (i, fit) in [ImageFit::Fill, ImageFit::Contain, ImageFit::Cover].into_iter().enumerate() {
        let x = 8.0 + 78.0 * i as f32;
        assert!(enc.rect(x, 8.0, 70.0, 40.0, 0xD8D2C8FF, FillOpts::default()));
        image(&mut enc, 0, fit, ImageSampling::Linear, [x, 8.0, 70.0, 40.0], FULL, 1.0, 0.0);
    }
    c.case("G-09", "g09_image_fit", enc.finish(), 2.0, &[(0, &photo)], Gate::Ssim, "the 64x48 photo into 70x40 boxes (grey behind): fill stretches, contain letterboxes (centred), cover crops (centred); the transparent disc shows the box colour");

    let mut enc = begin(300.0, 64.0, &[(0, &photo)]);
    for i in 0..10 {
        assert!(enc.rect(15.0 * i as f32 * 2.0, 0.0, 15.0, 64.0, 0x2B2A28FF, FillOpts::default()));
    }
    image(&mut enc, 0, ImageFit::Fill, ImageSampling::Linear, [6.0, 8.0, 64.0, 48.0], [0.0, 0.0, 0.5, 0.5], 1.0, 0.0);
    image(&mut enc, 0, ImageFit::Fill, ImageSampling::Linear, [78.0, 8.0, 64.0, 48.0], FULL, 0.5, 0.0);
    image(&mut enc, 0, ImageFit::Cover, ImageSampling::Linear, [150.0, 8.0, 64.0, 48.0], [0.25, 0.25, 0.75, 0.75], 1.0, 14.0);
    assert!(enc.push() && enc.translate(256.0, 32.0) && enc.rotate(0.35) && enc.alpha(0.8));
    image(&mut enc, 0, ImageFit::Contain, ImageSampling::Linear, [-32.0, -24.0, 64.0, 48.0], FULL, 1.0, 8.0);
    assert!(enc.pop());
    c.case("G-09", "g09_image_src_alpha_radius", enc.finish(), 2.0, &[(0, &photo)], Gate::Ssim, "over stripes: src (0, 0, 0.5, 0.5) stretched; alpha 0.5; cover of src (0.25, 0.25, 0.75, 0.75) with radius 14; contain radius 8 rotated 0.35 under a scope alpha 0.8 (radius clips the box, not the fitted image)");

    let mut enc = begin(150.0, 72.0, &[(0, &art)]);
    image(&mut enc, 0, ImageFit::Fill, ImageSampling::Linear, [4.0, 4.0, 64.0, 64.0], FULL, 1.0, 0.0);
    image(&mut enc, 0, ImageFit::Fill, ImageSampling::Nearest, [82.0, 4.0, 64.0, 64.0], FULL, 1.0, 0.0);
    c.case("G-09", "g09_image_sampling", enc.finish(), 2.0, &[(0, &art)], Gate::Ssim, "8x8 pixel art magnified 8x: linear (bilinear on premultiplied texels, texel centres at +0.5, clamp to edge) and nearest");

    let mut enc = begin(220.0, 56.0, &[]);
    assert!(enc.image_def(2, 32, 32, sha256(b"absent from this device")));
    assert!(enc.image_def(3, 10, 10, photo.sha256()));
    image(&mut enc, 2, ImageFit::Cover, ImageSampling::Linear, [8.0, 8.0, 60.0, 40.0], FULL, 1.0, 8.0);
    image(&mut enc, 3, ImageFit::Contain, ImageSampling::Linear, [80.0, 8.0, 60.0, 40.0], FULL, 0.6, 0.0);
    assert!(enc.image_placeholder(152.0, 8.0, 60.0, 40.0, 1.0, 12.0));
    c.case("G-09", "g09_image_missing", enc.finish(), 2.0, &[(3, &photo)], Gate::Ssim, "neutral grey #808080 over the box: slot 2 has no texture on this device (radius 8); slot 3's texture is 64x48 but IMAGE_DEF says 10x10 (alpha 0.6); the encoder's placeholder RRECT for a slot missing at encode time (radius 12)");
}

/// T-30 (`crates/meowpuut-script/tests/g10_textbox.rs:31`): zh-Hant / en / ja (and ko) samples.
const T30: [&str; 5] = [
    "米米莫與莫莫在Meowpuut鍵盤上玩耍，ねこも一緒です。Hello-world!",
    "日本語ひらがなカタカナ漢字とEnglish words mixed（括弧の中）！",
    "第一行\n\n第三行 with supercalifragilisticexpialidocious word",
    "中文排版測試：禁則處理「貓咪」與…省略號、句號。",
    "한국어 한글 mixed with 中文 and ASCII 12345.",
];
const T30_WIDTHS: [f32; 4] = [60.0, 96.0, 140.0, 220.0];
const TEXT_INK: u32 = 0x1122_33FF;
const BOX_TINT: u32 = 0xE6EC_F5FF;

fn text_opts(size: f32, line_height: f32, align: u8, valign: u8) -> TextBoxOpts<'static> {
    TextBoxOpts {
        size,
        line_height,
        color: TEXT_INK,
        align,
        valign,
        weight: 1,
        family: 0,
        overflow: Overflow::Clip,
        max_lines: 32,
        max_size: TEXT_BOX_SIZE_MAX_TEXT_HOST,
        spans: &[],
    }
}

/// The glyph-index span over the first occurrence of `needle` in `text`.
fn span_over(text: &str, needle: &str, color: u32, weight: u8, style: u8) -> InputSpan {
    let at = text.find(needle).unwrap_or_else(|| panic!("{needle:?} not in {text:?}"));
    let from = text[..at].chars().count();
    InputSpan { from, to: from + needle.chars().count(), color, weight, style }
}

fn g10(c: &mut Corpus) {
    let begin = |w: f32, h: f32| {
        let mut enc = Encoder::new(w, h, BudgetCfg::KEYBOARD_THEME);
        assert!(enc.clear(0xFFFFFFFF));
        enc
    };

    for (k, sample) in T30.iter().enumerate() {
        let tall = |w: f32| measure_text(sample, w, 14.0, 1.25, TEXT_BOX_SIZE_MAX_TEXT_HOST).total_height;
        let view_h = (T30_WIDTHS.iter().map(|&w| tall(w)).fold(0.0, f32::max) + 16.0).ceil();
        let mut enc = begin(8.0 + T30_WIDTHS.iter().map(|w| w + 16.0).sum::<f32>() - 8.0, view_h);
        let mut x = 8.0;
        for w in T30_WIDTHS {
            assert!(enc.rect(x, 8.0, w, tall(w), BOX_TINT, FillOpts::default()));
            assert!(enc.text_box(sample, x, 8.0, w, 400.0, text_opts(14.0, 1.25, 0, 0)));
            x += w + 16.0;
        }
        let note = format!("T-30 sample {k} (g10_textbox.rs:31) in boxes 60 / 96 / 140 / 220 wide (h 400, size 14, lineHeight 1.25, regular, left / top, clip, maxLines 32, text-host max size 96); the tint is box width x textMetrics height");
        c.case("G-10", &format!("g10_t30_{k}"), enc.finish(), 2.0, &[], Gate::Ssim, &note);
    }

    let mut enc = begin(392.0, 224.0);
    for valign in 0..3u8 {
        for align in 0..3u8 {
            let (x, y) = (8.0 + 128.0 * f32::from(align), 8.0 + 72.0 * f32::from(valign));
            assert!(enc.rect(x, y, 120.0, 64.0, BOX_TINT, FillOpts::default()));
            assert!(enc.text_box("米米莫與莫莫\nMeowpuut", x, y, 120.0, 64.0, text_opts(14.0, 1.25, align, valign)));
        }
    }
    c.case("G-10", "g10_align_valign", enc.finish(), 2.0, &[], Gate::Ssim, "align left / center / right (columns) x valign top / middle / bottom (rows) in 120x64 boxes; a forced \\n line break");

    let para = "Justify widens the gaps between words, never letters inside a word. 米米莫在鍵盤上，莫莫在日本。\nLast line stays left.";
    let h = measure_text(para, 150.0, 12.0, 1.4, TEXT_BOX_SIZE_MAX_TEXT_HOST).total_height;
    let mut enc = begin(332.0, (h + 16.0).ceil());
    for (i, align) in [0u8, 3].into_iter().enumerate() {
        let x = 8.0 + 166.0 * i as f32;
        assert!(enc.rect(x, 8.0, 150.0, h, BOX_TINT, FillOpts::default()));
        assert!(enc.text_box(para, x, 8.0, 150.0, h, text_opts(12.0, 1.4, align, 0)));
    }
    c.case("G-10", "g10_justify", enc.finish(), 2.0, &[], Gate::Ssim, "left vs justify (150 wide, size 12, lineHeight 1.4): justify widens spaces and CJK gaps only, never inside a Latin word; a paragraph's last line (before \\n and at the end) stays left");

    let long = "Meowpuut cats nap on the keyboard all afternoon and dream of fish";
    let mut enc = begin(498.0, 72.0);
    for (i, (overflow, max_lines, h)) in [(Overflow::Clip, 2, 56.0), (Overflow::Ellipsis, 2, 56.0), (Overflow::Ellipsis, 32, 2.5 * 17.5)].into_iter().enumerate() {
        let x = 12.0 + 162.0 * i as f32;
        assert!(enc.rect(x, 8.0, 150.0, h, BOX_TINT, FillOpts::default()));
        assert!(enc.text_box(long, x, 8.0, 150.0, h, TextBoxOpts { overflow, max_lines, ..text_opts(14.0, 1.25, 0, 0) }));
    }
    c.case("G-10", "g10_overflow", enc.finish(), 2.0, &[], Gate::Ssim, "150 wide: maxLines 2 clip; maxLines 2 ellipsis (U+2026 replaces the tail of line 2 in the encoder's text; MPGT lacks it, so it is a tofu here); box h 2.5 lines -> 2 lines with ellipsis");

    let styled = "Bold red, italic, underlined, struck; 貓咪 overlap wins.";
    let spans = [
        span_over(styled, "Bold red", 0xC0392BFF, 3, 0),
        span_over(styled, "italic", TEXT_INK, 1, 0b001),
        span_over(styled, "underlined", 0x1F6FEBFF, 1, 0b010),
        span_over(styled, "struck", TEXT_INK, 1, 0b100),
        span_over(styled, "貓咪 overlap", 0x1F6FEBFF, 1, 0b110),
        span_over(styled, "overlap", 0x2E8B57FF, 3, 0b011),
    ];
    let mut enc = begin(392.0, 112.0);
    assert!(enc.rect(8.0, 8.0, 376.0, 56.0, BOX_TINT, FillOpts::default()));
    assert!(enc.text_box(styled, 8.0, 8.0, 376.0, 56.0, TextBoxOpts { spans: &spans, ..text_opts(16.0, 1.5, 0, 1) }));
    assert!(enc.text_box("Pixel 像素 font 12 · light", 8.0, 72.0, 376.0, 32.0, TextBoxOpts { family: 4, weight: 0, ..text_opts(12.0, 1.25, 1, 1) }));
    c.case("G-10", "g10_spans", enc.finish(), 2.0, &[], Gate::Ssim, "spans (glyph indices -> byte ranges): bold red; italic; blue underline; strike; blue underline + strike over 貓咪 overlap, then a later green bold italic underline span over overlap (the later span wins per glyph, so the bars split by colour); one bar per run sharing bit and colour, spaces inside a run included. Second box: family pixel (4), weight light, centred");

    let mut enc = begin(200.0, 120.0);
    assert!(enc.push() && enc.clip(8.0, 8.0, 184.0, 104.0) && enc.translate(100.0, 60.0) && enc.rotate(-0.2) && enc.scale(1.3, 1.3) && enc.alpha(0.6));
    assert!(enc.rect(-60.0, -24.0, 120.0, 48.0, BOX_TINT, FillOpts::default()));
    assert!(enc.text_box("旋轉 rotated 文字 text in a scope", -60.0, -24.0, 120.0, 48.0, text_opts(12.0, 1.25, 1, 1)));
    assert!(enc.pop());
    c.case("G-10", "g10_xform_alpha", enc.finish(), 2.0, &[], Gate::Ssim, "a centred / middle box under translate, rotate -0.2, scale 1.3 and a scope alpha 0.6, clipped to (8, 8, 184, 104)");
}

/// Program sprites (abi item 11, `C§8.3`, `L§9.4`): `draw.sprite` (scale, rot, flipX) and the
/// `sprite` particle shape, each one `.mdl` replayed under two kits (only the textures change).
fn sprites(c: &mut Corpus) {
    for (src, row, base, what) in [
        (crate::vectors::SPRITE_SRC, "SPRITE", "sprite_draw", "draw.sprite: fish x4, fish x4 flipX, star x6 rot 0.6, fish x3 rot -1.2 flipX, star x2.5 (fractional), fish x8; clear #101018"),
        (crate::vectors::SPRITE_PARTICLES_SRC, "G-07", "g07_particles_sprite", "5 star particles at x = 40 + 60 i, size 10 + 6 i, t = 0.1875 i: colour mix_srgb(#FFFFFF, #80C0FF, t) times the nearest-sampled star; clear #101018"),
    ] {
        let mut vm = crate::vectors::canvas_vm(src, 1);
        vm.step(VmEvent::Start).expect("sprite start");
        let mdl = vm.render_view(0).expect("sprite view").mdl.to_vec();
        let table = vm.module().ext.sprites.clone();
        for (kit, kit_rgba) in crate::vectors::sprite_kits() {
            let name = format!("{base}_{kit}");
            let note = format!("{what}; sprites resolved under {kit} (sprites.kit_rgba), VM seed 1, view after start");
            let sk = SpriteKit { kit, kit_rgba, sprites: &table };
            c.case_with(row, &name, mdl.clone(), 2.0, &[], Some(sk), Gate::Ssim, &note);
        }
    }
}
