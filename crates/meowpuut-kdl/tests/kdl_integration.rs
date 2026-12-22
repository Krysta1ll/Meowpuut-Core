//! Integration contracts for custom L2 shader emission, live 字景 arrival clock,
//! `eval_view_to_mdl1` (`draw.field` scene views), and glyph-bbox mask extraction.

use meowpuut_kdl::builder::{build_keyboard, KeyMetric, KeyRole, LayoutState, ThemeSource};
use meowpuut_kdl::eval_view_to_mdl1;
use meowpuut_kdl::raster::rasterize_glyph_mask_with;
use meowpuut_script::drawlist::view_eval::ViewEnv;
use meowpuut_script::drawlist::{
    eval_anim_entry, validate, BudgetCfg, FrameState, OpIter, TouchSlot, OP_ANIM_ENTRY, OP_SHADER_DEF, OP_SHADE_RECT,
};
use meowpuut_script::shade::SHADER_KIND_MEW;
use meowpuut_script::ParamOverrides;

fn sample_layout(clock_ms: f32) -> LayoutState {
    LayoutState {
        clock_ms,
        keys: vec![
            KeyMetric {
                id: "r0c0".into(),
                label: "q".into(),
                hint: String::new(),
                pinyin_hint: String::new(),
                x: 4.0,
                y: 88.0,
                w: 36.0,
                h: 43.0,
                corner_radius: 8.5,
                row: 0,
                col: 0,
                role: KeyRole::Character,
                icon_id: 0,
                has_menu_dot: false,
                dimmed: false,
                label_pt: 0.0,
            },
            KeyMetric {
                id: "r3c4".into(),
                label: "確認".into(),
                hint: String::new(),
                pinyin_hint: String::new(),
                x: 310.0,
                y: 250.0,
                w: 88.0,
                h: 43.0,
                corner_radius: 8.5,
                row: 3,
                col: 4,
                role: KeyRole::Accent,
                icon_id: 0,
                has_menu_dot: false,
                dimmed: false,
                label_pt: 16.0,
            },
        ],
        ..LayoutState::default()
    }
}

#[test]
fn custom_l2_deck_and_cap_shaders_emit_all_three_targets_and_shade_rects() {
    let src = "@meow 8.0 for keyboard.theme
palette light {
  deck: #E9EEF4
  keys: #F3F6FA text #1B2733
  accent: #3E6B68
}
fn swirl(uv: vec2, time: num, accent: vec3) -> vec4 {
  return vec4(accent * (0.5 + 0.5 * sin(uv.x * 6.0 + time)), 0.6)
}
fn glint(keyUV: vec2, deckUV: vec2, time: num, pressAge: num) -> vec4 {
  return vec4(vec3(deckUV.x, keyUV.y, clamp(pressAge, 0.0, 1.0)), 0.35 + 0.1 * sin(time))
}
deckShader @ 40% { use swirl }
capShader @ 50% { use glint }
";
    let layout = sample_layout(0.0);
    let mdl = build_keyboard(ThemeSource::Meow { source: src, params: &ParamOverrides::default() }, &layout)
        .expect("custom L2 shader theme builds");
    let cfg = BudgetCfg::KEYBOARD_THEME;
    let (_, iter) = OpIter::new_checked(&mdl, cfg.max_bytes, cfg.max_ops).expect("valid MDL1");
    let mut deck_targets = Vec::new();
    let mut cap_targets = Vec::new();
    let mut shade_ids = Vec::new();
    for op in iter {
        if op.opcode == OP_SHADER_DEF && op.payload[2] == SHADER_KIND_MEW {
            let id = u16::from_le_bytes([op.payload[0], op.payload[1]]);
            let code_len = u16::from_le_bytes([op.payload[14], op.payload[15]]) as usize;
            let code = std::str::from_utf8(&op.payload[16..16 + code_len]).unwrap();
            assert!(!code.is_empty());
            if id == 2 {
                deck_targets.push((op.flags, op.payload[3]));
            } else if id == 3 {
                cap_targets.push((op.flags, op.payload[3]));
            }
        } else if op.opcode == OP_SHADE_RECT {
            shade_ids.push(u16::from_le_bytes([op.payload[0], op.payload[1]]));
        }
    }
    assert_eq!(deck_targets, vec![(0, 102), (1, 102), (2, 102)]);
    assert_eq!(cap_targets, vec![(0, 127), (1, 127), (2, 127)]);
    assert_eq!(shade_ids, vec![2, 3, 3]);
}

#[test]
fn zijing_clock_advances_arrival_and_eval_view_to_mdl1_lowers_draw_field() {
    let t0 = build_keyboard(ThemeSource::Builtin("glyph"), &sample_layout(0.0)).expect("t=0 glyph");
    let t0_again = build_keyboard(ThemeSource::Builtin("glyph"), &sample_layout(0.0)).expect("t=0 deterministic");
    let t350 = build_keyboard(ThemeSource::Builtin("glyph"), &sample_layout(350.0)).expect("t=350ms glyph");
    assert_eq!(t0, t0_again, "clock_ms=0 must remain deterministic");
    assert_ne!(t0, t350, "clock_ms>0 must advance 字景 arrival progression");

    let view_src = "@meow 8.0 for deco.wallpaper
view {
  draw.clear(#EFE6DE)
  draw.field(\"sea\", 0, 0, box.w, box.h, {cell: 6, passes: 2})
}
";
    let env = ViewEnv { box_w: 402.0, box_h: 297.0, clock_ms: 250.0, ..ViewEnv::default() };
    let mdl = eval_view_to_mdl1(view_src, None, &ParamOverrides::default(), None, &env)
        .expect("draw.field scene view evaluates to MDL1");
    let cfg = BudgetCfg::KEYBOARD_THEME;
    let hdr = validate(&mdl, cfg.max_bytes, cfg.max_ops).expect("valid scene MDL1");
    assert!(hdr.op_count > 5);
}

#[test]
fn glyph_mask_captures_system_font_labels_and_key_indices() {
    let mdl = build_keyboard(ThemeSource::Builtin("current"), &sample_layout(0.0)).expect("current");
    let (w, h, mask, bboxes) = rasterize_glyph_mask_with(&mdl, &FrameState::default(), 2.0, None)
        .expect("glyph mask");
    assert_eq!(mask.len(), (w * h * 4) as usize);
    assert!(mask.chunks_exact(4).any(|px| px[0] == 255), "mask must paint system-font ink white");
    assert!(bboxes.iter().any(|b| b.key_index == Some(0) && b.text == "q" && !b.pixel_atlas));
    assert!(bboxes.iter().any(|b| b.key_index == Some(1) && b.text == "確認" && !b.pixel_atlas));
}

#[test]
fn press_balloon_rises_like_ios_preview_rise() {
    let layout = LayoutState { popup_key: Some(0), ..sample_layout(0.0) };
    let mdl = build_keyboard(ThemeSource::Builtin("current"), &layout).unwrap();
    let (_, ops) = OpIter::new_checked(&mdl, 1 << 20, u16::MAX).unwrap();
    let entry = ops.filter(|op| op.opcode == OP_ANIM_ENTRY).map(|op| op.payload.to_vec()).collect::<Vec<_>>();
    assert_eq!(entry.len(), 1, "one rise for the balloon");
    let dy = |clock_ms: f32, up_ms: f32| {
        let mut f = FrameState { clock_ms, ..FrameState::default() };
        f.touches[0] = TouchSlot { key_index: 0, active: true, down_ms: 0.0, up_ms };
        eval_anim_entry(&entry[0], &f).unwrap().dy
    };
    // KeyBalloonView `previewRise`: 2.5 pt -> 0 over 60 ms on CA easeOut, cubic-bezier(0, 0, 0.58, 1)
    // (y = 0.68464 at half time, solved independently).
    assert_eq!(dy(0.0, -1.0), 2.5);
    assert!((dy(30.0, -1.0) - 2.5 * (1.0 - 0.68464)).abs() < 1.0e-3);
    assert_eq!(dy(60.0, -1.0), 0.0);
    assert_eq!(dy(20.0, 10.0), 0.0, "a released key's balloon is at rest");
}

/// `CLIP` pixel rule (`CANVAS.md` §8.5, the GPU hosts' rule): a pixel is inside iff its centre is
/// inside the transformed rect, half-open (left/top edge in, right/bottom edge out) — no margin,
/// no outward rounding — and a rotated clip is the rotated rect, not its bounding box.
#[test]
fn clip_inside_iff_pixel_centre_inside_transformed_rect() {
    use meowpuut_kdl::raster::rasterize_rgba;
    use meowpuut_script::drawlist::Encoder;
    let covered = |mdl: &[u8], scale: f32| {
        let (w, _, rgba) = rasterize_rgba(mdl, &FrameState::default(), scale).expect("valid list");
        move |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize] == 255
    };

    // Device x edges 3.5 / 9.5 (centres on both edges), y edges 2.3 / 8.3 at scale 2.
    let mut enc = Encoder::new(8.0, 6.0, BudgetCfg::KEYBOARD_THEME);
    assert!(enc.push() && enc.translate(0.25, 0.15) && enc.scale(1.5, 1.0) && enc.clip(1.0, 1.0, 2.0, 3.0));
    assert!(enc.clear(0xFF00_00FF) && enc.pop());
    let inside = covered(&enc.finish(), 2.0);
    for y in 0..12 {
        for x in 0..16 {
            assert_eq!(inside(x, y), (3..9).contains(&x) && (2..8).contains(&y), "axis-aligned clip at px ({x}, {y})");
        }
    }

    // A 10 × 10 square turned 45° about (10, 10): the diamond |dx| + |dy| < 5√2 (centre sums are integers).
    let mut enc = Encoder::new(20.0, 20.0, BudgetCfg::KEYBOARD_THEME);
    assert!(enc.push() && enc.translate(10.0, 10.0) && enc.rotate(std::f32::consts::FRAC_PI_4) && enc.clip(-5.0, -5.0, 10.0, 10.0));
    assert!(enc.clear(0xFF00_00FF) && enc.pop());
    let inside = covered(&enc.finish(), 1.0);
    for y in 0..20 {
        for x in 0..20 {
            let l1 = (x as f32 + 0.5 - 10.0).abs() + (y as f32 + 0.5 - 10.0).abs();
            assert_eq!(inside(x, y), l1 < 5.0 * std::f32::consts::SQRT_2, "rotated clip at px ({x}, {y})");
        }
    }
}

/// A secret field's text never enters the 字景 world, whatever a host sends; kinds and flags outside the wire are refused.
#[test]
fn glyph_event_wire_keeps_no_secret_text() {
    use meowpuut_kdl::builder::{glyph_event_from_wire, GlyphEvent};
    for kind in [0, 5] {
        match glyph_event_from_wire(kind, 1.0, 2.0, 0b100, "hunter2", 7) {
            Some(GlyphEvent::Letter { letter: text, .. } | GlyphEvent::Committed { text, .. }) => assert!(text.is_empty(), "kind {kind} kept secret text"),
            _ => panic!("kind {kind} refused"),
        }
    }
    // 6 and 7 are the cats' cheers (the language key's strip); 8 is past the wire.
    assert!(matches!(glyph_event_from_wire(6, 0.0, 0.0, 0, "", 0), Some(GlyphEvent::Cheer { .. })));
    assert!(matches!(glyph_event_from_wire(7, 0.0, 0.0, 0, "", 0), Some(GlyphEvent::Cheer { .. })));
    assert!(glyph_event_from_wire(8, 0.0, 0.0, 0, "", 0).is_none());
    assert!(glyph_event_from_wire(0, 0.0, 0.0, 0b1_0000, "a", 1).is_none());
}

#[test]
fn high_density_vector_theme_imports_formats_compiles_and_validates() {
    use meowpuut_kdl::builder::{build_keyboard_thm, compile_thm, ThmCompileOptions};
    use meowpuut_kdl::thm;
    use meowpuut_script::drawlist::validate::validate_with_max_version;
    use meowpuut_script::drawlist::VERSION_V3;

    // Build a >50 KiB, >10,000-vertex @meow 8.0 keyboard.theme using packed vertex batches.
    let mut src = String::from(
        "@meow 8.0 for keyboard.theme\n\
         palette light {\n  deck: #E9EEF4\n  keys: #F3F6FA\n  accent: #3E6B68\n}\n",
    );
    let batch_count = 52usize;
    let pts_per_batch = 210usize;
    for b in 0..batch_count {
        src.push_str(&format!("let P{b} = ["));
        for i in 0..pts_per_batch {
            if i > 0 {
                src.push(',');
            }
            let mv = if i == 0 { 1u64 } else { 0u64 };
            let x = 200u64 + ((i * 7 + b * 3) % 1600) as u64;
            let y = 150u64 + ((i * 5 + b * 11) % 1200) as u64;
            let packed = (mv << 22) | (x << 11) | y;
            src.push_str(&packed.to_string());
        }
        src.push_str("]\n");
    }
    src.push_str(
        "fn emitBatch(pts: [num; 210], c: color) {\n\
         \x20 let sx = box.w / 2048.0\n\
         \x20 let sy = box.h / 1536.0\n\
         \x20 draw.path(c) {\n\
         \x20   for i in 0..210 {\n\
         \x20     let v = pts[i]\n\
         \x20     let mv = floor(v / 4194304.0)\n\
         \x20     let r = v - mv * 4194304.0\n\
         \x20     let qx = floor(r / 2048.0)\n\
         \x20     let qy = r - qx * 2048.0\n\
         \x20     if mv > 0.5 {\n\
         \x20       path.move(qx * sx, qy * sy)\n\
         \x20     } else {\n\
         \x20       path.line(qx * sx, qy * sy)\n\
         \x20     }\n\
         \x20   }\n\
         \x20   path.close()\n\
         \x20 }\n\
         }\n\
         view backdrop {\n\
         \x20 draw.clear(#E9EEF4)\n",
    );
    for b in 0..batch_count {
        src.push_str(&format!("  emitBatch(P{b}, #D0DCE8)\n"));
    }
    src.push_str("}\n");

    assert!(src.len() > 50 * 1024, "expected >50 KiB script, got {}", src.len());
    let imported = meowpuut_theme_import::import_theme(src.as_bytes(), &[]);
    assert!(imported.ok, "import_theme failed: {:?}", imported.diagnostics);
    meowpuut_script::share::share_forms(&src).expect("canonical format and reparse must fit program limits");

    let compiled = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default())
        .expect("high-density vector theme compiles to THM1");
    assert!(compiled.bytes.len() < thm::MAX_BYTES);
    let opened = thm::open(&compiled.bytes).expect("valid THM1");
    let built = build_keyboard_thm(&opened, &sample_layout(0.0)).expect("builds keyboard MDL1");
    validate_with_max_version(
        &built.mdl,
        BudgetCfg::KEYBOARD_THEME.max_bytes,
        BudgetCfg::KEYBOARD_THEME.max_ops,
        VERSION_V3,
    )
    .expect("built MDL1 passes v3 validation with >10k path points");
}
