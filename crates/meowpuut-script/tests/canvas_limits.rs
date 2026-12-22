//! CANVAS-LIMITS (G-1 … G-5): canvas budgets, wide sprites, `zj.*` colours, the 字景 pixel
//! art calls, `draw.glyphRow`, and the flash limiter's coverage of them.

use meowpuut_script::drawlist::{OpIter, OP_GLYPH_RUN, OP_PIXEL_BITS, OP_RECT, OP_SPRITE};
use meowpuut_script::host::HostId;
use meowpuut_script::mbc::ext::{decode_ext, encode_ext, ExtTable};
use meowpuut_script::mbc::verify::Policy;
use meowpuut_script::mbc::vm::{Vm, VmEvent};
use meowpuut_script::mbc::{SpriteDef, SpriteInk};
use meowpuut_script::{check, compile_mbc, Code, ParamOverrides};

fn codes(src: &str, host: Option<&str>) -> Vec<Code> {
    check(src, host).diagnostics.iter().map(|d| d.code).collect()
}

fn vm(src: &str, seed: u64) -> Vm {
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let mbc = compile_mbc(src, &policy, &ParamOverrides::default()).unwrap_or_else(|r| panic!("{:?}", r.diagnostics)).value;
    Vm::new(&mbc, &policy, seed).expect("vm")
}

fn ops(mdl: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let (_, it) = OpIter::new_checked(mdl, usize::MAX, u16::MAX).expect("valid MDL1");
    it.map(|op| (op.opcode, op.payload.to_vec())).collect()
}

fn render(src: &str) -> Vec<(u8, Vec<u8>)> {
    let mut vm = vm(src, 7);
    ops(vm.render_view(0).expect("view").mdl)
}

const CANVAS: &str = "@meow 8.0 for keyboard.canvas\n";

#[test]
fn wide_sprites_check_per_host() {
    let big = format!(
        "{CANVAS}sprite s 18x1 [#2B2725, zj.fur, kit.ink, zj.cream, #1, #2, #3, #4, #5, #6, #7, #8, #9, #A, #B] {{\n  123456789abcdef123\n}}\nview {{\n  draw.sprite(s, 160, 80)\n}}\n"
    );
    let c = codes(&big, None);
    assert!(c.iter().all(|c| *c != Code::ESpr001 && *c != Code::ESpr002), "{c:?}");
    // A colour index past the palette is still E-SPR-001.
    let past = format!("{CANVAS}sprite s 2x1 [kit.ink] {{\n  12\n}}\nview {{\n  draw.sprite(s, 10, 10)\n}}\n");
    assert!(codes(&past, None).contains(&Code::ESpr001));
    // keyboard.theme keeps 16x16, 7 kit colours.
    let theme = "@meow 8.0 for keyboard.theme\nsprite s 2x1 [#2B2725] {\n  1.\n}\n";
    assert!(codes(theme, None).contains(&Code::ESpr002), "{:?}", codes(theme, None));
    let theme_big = "@meow 8.0 for keyboard.theme\nsprite s 17x1 [kit.ink] {\n  11111111111111111\n}\n";
    assert!(codes(theme_big, None).contains(&Code::ESpr001));
}

#[test]
fn sprite_records_round_trip_and_kit_only_stays_narrow() {
    let narrow = SpriteDef { w: 2, h: 1, palette: vec![SpriteInk::Kit(0)], pixels: vec![1, 0] };
    let wide = SpriteDef {
        w: 32,
        h: 32,
        palette: (0..15).map(|i| if i == 3 { SpriteInk::Kit(2) } else { SpriteInk::Fixed(0x1020_30FF + i) }).collect(),
        pixels: (0..1024).map(|i| (i % 16) as u8).collect(),
    };
    for (sprite, flags) in [(narrow, 0u8), (wide, 1)] {
        let ext = ExtTable { sprites: vec![sprite.clone()], ..ExtTable::default() };
        let mut out = Vec::new();
        encode_ext(&ext, None, &mut out);
        assert_eq!(out[8 + 3], flags, "sprite flags byte");
        let (back, _) = decode_ext(&out, 0, 0).expect("decodes");
        assert_eq!(back.sprites, vec![sprite]);
    }
    // The pre-G-3 bytes of a kit-only sprite: w h colours pad palette pixels.
    let ext = ExtTable { sprites: vec![SpriteDef { w: 2, h: 1, palette: vec![SpriteInk::Kit(5)], pixels: vec![1, 0] }], ..ExtTable::default() };
    let mut out = Vec::new();
    encode_ext(&ext, None, &mut out);
    assert_eq!(&out[8..14], &[2, 1, 1, 0, 5, 0x10]);
}

#[test]
fn wide_palette_with_only_kit_entries_is_rejected() {
    let ext = ExtTable { sprites: vec![SpriteDef { w: 1, h: 1, palette: vec![SpriteInk::Fixed(0xFF)], pixels: vec![1] }], ..ExtTable::default() };
    let mut out = Vec::new();
    encode_ext(&ext, None, &mut out);
    // Rewrite the fixed entry as a kit entry: same length, no fixed colour left.
    out[12..20].copy_from_slice(&[0, 3, 0, 0, 0, 0, 0, 0]);
    assert!(decode_ext(&out, 0, 0).is_err());
}

#[test]
fn zj_cat_is_one_mask_per_colour_in_a_scope() {
    let src = format!("{CANVAS}view {{\n  draw.zjCat(\"momo\", \"sit\", \"happy\", 160, 80, {{scale: 3, suit: true}})\n}}\n");
    let zc = |n| meowpuut_script::zj::colour(n).expect("zj colour");
    let pic = meowpuut_script::zj::cat(1, 2, 2, true, zc("ink"), zc("red")).expect("cat");
    let got: Vec<u8> = render(&src).iter().map(|o| o.0).collect();
    let mut want = vec![0x10, 0x12];
    want.extend(std::iter::repeat_n(OP_PIXEL_BITS, pic.layers.len()));
    want.push(0x11);
    assert_eq!(got, want);
}

#[test]
fn zj_stamp_keeps_every_colour_and_lit_windows() {
    let src = format!(
        "{CANVAS}view {{\n  draw.zjStamp(\"tram\", 100, 80, {{window: zj.gold}})\n  draw.zjStamp(\"tram\", 200, 80)\n}}\n"
    );
    let lit = meowpuut_script::zj::stamp(10, 1, 2, Some(3)).expect("stamp").layers.len();
    let dark = meowpuut_script::zj::stamp(10, 1, 2, None).expect("stamp").layers.len();
    let n = render(&src).iter().filter(|o| o.0 == OP_PIXEL_BITS).count();
    assert_eq!(n, lit + dark);
}

#[test]
fn zj_calls_and_glyph_rows_are_canvas_only() {
    for call in ["draw.zjCat(\"mimimo\", \"sit\", \"neutral\", 1, 1)", "draw.zjStamp(\"hut\", 1, 1)", "draw.glyphRow(\"grass\", 1, 1, 4)"] {
        let pet = format!("@meow 8.0 for deco.pet\nview {{\n  {call}\n}}\n");
        assert!(codes(&pet, None).contains(&Code::ECap001), "{call}: {:?}", codes(&pet, None));
        let canvas = format!("{CANVAS}view {{\n  {call}\n}}\n");
        assert!(codes(&canvas, None).is_empty(), "{call}: {:?}", codes(&canvas, None));
    }
}

#[test]
fn glyph_rows_are_decorative_and_keyed_by_the_run() {
    let src = format!("{CANVAS}view {{\n  draw.glyphRow(\"grass\", 20, 40, 24, {{seed: 3, jitter: 2}})\n}}\n");
    let row = |seed: u64| {
        let mut vm = vm(&src, seed);
        let ops = ops(vm.render_view(0).expect("view").mdl);
        let (op, p) = ops.into_iter().find(|o| o.0 == OP_GLYPH_RUN).expect("one GLYPH_RUN");
        assert_eq!(op, OP_GLYPH_RUN);
        assert_eq!(p[12], 1, "pixel atlas");
        let n = usize::from(u16::from_le_bytes([p[16], p[17]]));
        assert_eq!(n, 24);
        (0..n).map(|i| u32::from_le_bytes(p[24 + 12 * i..28 + 12 * i].try_into().unwrap())).collect::<Vec<_>>()
    };
    let pool: Vec<u32> = meowpuut_script::zj::POOLS[4].1.chars().map(u32::from).collect();
    let a = row(1);
    assert!(a.iter().all(|c| pool.contains(c)));
    assert_eq!(a, row(1), "same run key, same row");
    assert_ne!(a, row(2), "the host seed, not the program, picks the glyphs");
}

#[test]
fn glyph_pick_vectors_are_locked() {
    use meowpuut_script::zj::{mix32, row_glyph};
    assert_eq!(mix32(0), 0);
    assert_eq!(mix32(1), 0x514E_28B7);
    let picks: String = (0..8).map(|i| row_glyph("ab", 7, 0, i, 0).0).collect();
    assert_eq!(picks.len(), 8);
    assert!(row_glyph("abc", 1, 2, 3, 4).1.abs() <= 4);
}

#[test]
fn the_sprite_op_is_charged_and_capped_by_its_real_side() {
    let src = format!("{CANVAS}sprite s 32x1 [#FF0000] {{\n  11111111111111111111111111111111\n}}\nview {{\n  draw.sprite(s, 160, 80, {{scale: 100}})\n}}\n");
    let ops = render(&src);
    let p = &ops.iter().find(|o| o.0 == OP_SPRITE).expect("sprite").1;
    let scale = f32::from_le_bytes(p[12..16].try_into().unwrap());
    assert_eq!(scale, 2.0 * 160.0 / 32.0, "2x the short side over the sprite's own side");
}

#[test]
fn a_flashing_full_canvas_sprite_is_clamped() {
    let src = format!(
        "{CANVAS}cart {{\n  needs: draw time\n}}\nsprite b 1x1 [#000000] {{\n  1\n}}\nsprite w 1x1 [#FFFFFF] {{\n  1\n}}\nstate {{\n  n: num = 0\n}}\non tick {{\n  state.n = state.n + 1\n}}\nview {{\n  draw.clear(#808080)\n  if mod(state.n, 2) == 0 {{\n    draw.sprite(b, 160, 80, {{scale: 320}})\n  }} else {{\n    draw.sprite(w, 160, 80, {{scale: 320}})\n  }}\n}}\n"
    );
    let mut vm = vm(&src, 7);
    let mut clamped = 0;
    for _ in 0..60 {
        vm.step(VmEvent::Tick).expect("tick");
        let out = vm.render_view(0).expect("view");
        if out.flash_clamped {
            clamped += 1;
            assert!(ops(out.mdl).iter().any(|o| o.0 == OP_RECT), "a clamped sprite is drawn as its stand-in");
        }
    }
    assert!(clamped > 0, "the limiter sees sprites");
}

#[test]
fn a_slow_ramp_flash_is_clamped() {
    // Full-canvas grey ramping up and down in sub-threshold steps (≈0.07 relative luminance
    // per frame), 7.5 swings a second at 30 Hz: invisible to a frame-to-frame limiter.
    let src = format!(
        "{CANVAS}cart {{\n  needs: draw time\n  rate: 30\n}}\nstate {{\n  t: num = 0\n}}\non tick {{\n  state.t = state.t + 1\n}}\nview {{\n  let k = mod(state.t, 8) / 4\n  let v = 0.25 + 0.35 * min(k, 2 - k)\n  draw.clear(rgb(v, v, v))\n}}\n"
    );
    let mut vm = vm(&src, 7);
    let mut clamped = 0;
    for _ in 0..120 {
        vm.step(VmEvent::Tick).expect("tick");
        clamped += u32::from(vm.render_view(0).expect("view").flash_clamped);
    }
    assert!(clamped > 0, "a sub-threshold ramp still swings past 0.1 and is counted");
}


#[test]
fn zj_op_and_cell_caps_cover_the_art() {
    use meowpuut_script::zj::{cat, stamp, FACES, MAX_CELLS, MAX_OPS, POSES, STAMPS};
    let mut most = (0, 0);
    let mut seen = |p: meowpuut_script::zj::Picture| {
        most.0 = most.0.max(p.layers.len() + 2);
        most.1 = most.1.max(usize::from(p.w) * usize::from(p.h));
    };
    for who in 0..2 {
        for pose in 0..POSES.len() {
            for face in 0..FACES.len() {
                for suit in [false, true] {
                    seen(cat(who, pose, face, suit, 1, 2).expect("cat"));
                }
            }
        }
    }
    for s in 0..STAMPS.len() {
        seen(stamp(s, 1, 2, Some(3)).expect("stamp"));
    }
    assert!(most.0 <= MAX_OPS && most.1 <= MAX_CELLS, "{most:?}");
    assert_eq!(most.0, MAX_OPS, "MAX_OPS is the art's real worst case");
}

#[test]
fn sprites_holding_a_qr_finder_do_not_compile() {
    // A finder (7x7 nested squares) in two dark colours a fixed luma cut cannot split.
    let rows = ["1111111", "1222221", "1211121", "1211121", "1211121", "1222221", "1111111"];
    let src = format!(
        "{CANVAS}sprite s 7x7 [#000080, #C00000] {{\n{}\n}}\nview {{\n  draw.sprite(s, 10, 10)\n}}\n",
        rows.iter().map(|r| format!("  {r}")).collect::<Vec<_>>().join("\n")
    );
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let err = compile_mbc(&src, &policy, &ParamOverrides::default()).expect_err("E-SAF-004");
    assert!(err.diagnostics.iter().any(|d| d.code == Code::ESaf004), "{:?}", err.diagnostics);
    // A plain ring is fine.
    let ring = format!("{CANVAS}sprite s 3x3 [#000000] {{\n  111\n  1.1\n  111\n}}\nview {{\n  draw.sprite(s, 10, 10)\n}}\n");
    assert!(compile_mbc(&ring, &policy, &ParamOverrides::default()).is_ok());
}
