//! G-10 acceptance tests (`CANVAS.md` §8.10, `LANGUAGE.md` §16.4b, T-30) and
//! G-20 hard-invariant negative tests for rich multi-line text (`draw.textBox` / `draw.textMetrics`).

use meowpuut_script::drawlist::{
    decode_text_box, validate, validate_with_max_version, BudgetCfg, Encoder, OpIter, TextBoxOpts,
    ValidateError, OP_TEXT_BOX, VERSION, VERSION_V2,
};
use meowpuut_script::host::{Cap, HostId, Tier, PROFILES};
use meowpuut_script::mbc::format::{abc, encode, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG};
use meowpuut_script::mbc::host_abi::{self, DRAW_TEXT_METRICS_FN_ID};
use meowpuut_script::mbc::verify::{verify, Policy};
use meowpuut_script::mbc::vm::{Vm, VmEnv, VmEvent};
use meowpuut_script::mbc::MbcError;
use meowpuut_script::text::{
    is_no_line_end, is_no_line_start, justify_line_positions, layout_text_box, measure_text,
    InputSpan, Overflow, TEXT_BOX_SIZE_MAX_CANVAS, TEXT_BOX_SIZE_MAX_TEXT_HOST,
};
use meowpuut_script::{bake_view_mdl, check, compile_mbc, Code, ParamOverrides, Phase};

fn line_slices<'a>(text: &'a str, starts: &[u16]) -> Vec<&'a str> {
    let mut out = Vec::with_capacity(starts.len());
    for (i, &s) in starts.iter().enumerate() {
        let start = usize::from(s);
        let end = starts.get(i + 1).map_or(text.len(), |&n| usize::from(n));
        out.push(text[start..end].trim_end_matches('\n'));
    }
    out
}

#[test]
fn t30_mixed_zh_en_ja_corpus_metrics_match_mdl1_textbox() {
    let corpus = [
        "米米莫與莫莫在Meowpuut鍵盤上玩耍，ねこも一緒です。Hello-world!",
        "日本語ひらがなカタカナ漢字とEnglish words mixed（括弧の中）！",
        "第一行\n\n第三行 with supercalifragilisticexpialidocious word",
        "中文排版測試：禁則處理「貓咪」與…省略號、句號。",
        "한국어 한글 mixed with 中文 and ASCII 12345.",
    ];
    let size = 14.0f32;
    let line_height = 1.25f32;

    for sample in corpus {
        for width in [60.0f32, 96.0, 140.0, 220.0] {
            let m = measure_text(sample, width, size, line_height, TEXT_BOX_SIZE_MAX_TEXT_HOST);
            assert!(m.line_count >= 1);
            assert!((m.total_height - (m.line_count as f32) * (size * line_height)).abs() < 1e-4);

            let mut enc = Encoder::new(320.0, 480.0, BudgetCfg::WIDGET_VIEW);
            assert!(enc.text_box(
                sample,
                8.0,
                8.0,
                width,
                400.0,
                TextBoxOpts {
                    size,
                    line_height,
                    color: 0x1122_33FF,
                    align: 0,
                    valign: 0,
                    weight: 1,
                    family: 0,
                    overflow: Overflow::Clip,
                    max_lines: 32,
                    max_size: TEXT_BOX_SIZE_MAX_TEXT_HOST,
                    spans: &[],
                },
            ));
            let mdl = enc.finish();
            let (hdr, iter) = OpIter::new_checked(&mdl, 64 * 1024, 256).expect("valid MDL1 v2");
            assert_eq!(hdr.version, VERSION_V2);
            let op = iter.into_iter().next().expect("TEXT_BOX op");
            assert_eq!(op.opcode, OP_TEXT_BOX);
            let tb = decode_text_box(op.payload).expect("decode TEXT_BOX");

            // T-30: textMetrics line count & total height equal replayed TEXT_BOX output.
            assert_eq!(tb.line_starts.len() as u32, m.line_count, "sample={sample:?} w={width}");
            assert!(((tb.line_starts.len() as f32) * tb.line_h - m.total_height).abs() < 1e-4);

            // Re-running layout yields byte-identical `line_start[]`.
            let again = layout_text_box(
                sample,
                width,
                Some(400.0),
                size,
                line_height,
                32,
                Overflow::Clip,
                &[],
                TEXT_BOX_SIZE_MAX_TEXT_HOST,
            );
            assert_eq!(tb.line_starts, again.line_starts);
        }
    }
}

#[test]
fn kinsoku_cjk_hyphen_hanging_space_and_hard_break_rules() {
    let size = 10.0f32;

    // 1. Line-start kinsoku: `，` cannot start line 2 -> pulls `好` to line 2.
    let k1 = layout_text_box("你好，世界。", 20.0, None, size, 1.2, 32, Overflow::Clip, &[], 96.0);
    let l1 = line_slices(&k1.utf8, &k1.line_starts);
    assert_eq!(l1, vec!["你", "好，", "世", "界。"]);
    for line in &l1[1..] {
        if let Some(first) = line.chars().next() {
            assert!(!is_no_line_start(first), "line-start kinsoku violated on {line:?}");
        }
    }

    // 2. Line-end kinsoku: `「` cannot sit at the end of line 1 -> carried to line 2.
    let k2 = layout_text_box("這是「貓」", 30.0, None, size, 1.2, 32, Overflow::Clip, &[], 96.0);
    let l2 = line_slices(&k2.utf8, &k2.line_starts);
    assert_eq!(l2, vec!["這是", "「貓」"]);
    for line in &l2[..l2.len() - 1] {
        if let Some(last) = line.chars().last() {
            assert!(!is_no_line_end(last), "line-end kinsoku violated on {line:?}");
        }
    }

    // 3. Hyphen break opportunity after `-`.
    let hy = layout_text_box("co-op", 22.0, None, size, 1.2, 32, Overflow::Clip, &[], 96.0);
    assert_eq!(line_slices(&hy.utf8, &hy.line_starts), vec!["co-", "op"]);

    // 4. Hanging spaces do not count toward width or start line 2.
    let sp = layout_text_box("ab   cd", 14.0, None, size, 1.2, 32, Overflow::Clip, &[], 96.0);
    let lsp = line_slices(&sp.utf8, &sp.line_starts);
    assert_eq!(lsp, vec!["ab   ", "cd"]);
    assert!((sp.metrics.max_line_width - 11.2).abs() < 1e-3);

    // 5. Oversized single word hard-breaks on glyph boundary.
    let hb = layout_text_box("abcdefghij", 18.0, None, size, 1.2, 32, Overflow::Clip, &[], 96.0);
    assert!(hb.line_starts.len() >= 3);
    assert_eq!(line_slices(&hb.utf8, &hb.line_starts).concat(), "abcdefghij");
}

#[test]
fn justify_overflow_ellipsis_and_multibyte_span_conversion() {
    let size = 10.0f32;
    // Justify stretches spaces & CJK boundaries on non-last lines, leaves last line left-aligned.
    let pos_mid = justify_line_positions("Hi 貓咪", 60.0, size, false);
    let pos_last = justify_line_positions("Hi 貓咪", 60.0, size, true);
    assert_eq!(pos_mid.len(), 5);
    assert!(pos_mid[4] > pos_last[4], "justified non-last line should expand");
    // Intra-word Latin 'H'->'i' is NOT stretched (`0.66 * 10 = 6.6`); total = (0.66+0.32+0.30+1+1)*10 = 32.8.
    assert!((pos_mid[1] - pos_mid[0] - 6.6).abs() < 1e-4);
    assert!((pos_last[4] + 10.0 - 32.8).abs() < 1e-3);

    // Overflow ellipsis + multibyte glyph-index spans converted to UTF-8 byte offsets and clamped.
    let src = "你好世界這是很長的測試文字";
    let spans = [
        InputSpan { from: 0, to: 2, color: 0xFF00_00FF, weight: 3, style: 0b001 }, // "你好" -> bytes 0..6
        InputSpan { from: 2, to: 10, color: 0x00FF_00FF, weight: 1, style: 0b110 }, // truncated at ellipsis
    ];
    let lay = layout_text_box(src, 40.0, Some(15.0), size, 1.2, 32, Overflow::Ellipsis, &spans, 96.0);
    assert_eq!(lay.line_starts, vec![0]);
    assert!(lay.utf8.ends_with('…'));
    assert_eq!(lay.utf8, "你好世…");
    assert_eq!(lay.spans.len(), 2);
    assert_eq!((lay.spans[0].start, lay.spans[0].end), (0, 6));
    assert_eq!((lay.spans[1].start, lay.spans[1].end), (6, 9)); // clamped before `…`

    // > 1024 byte input stays <= 1024 UTF-8 bytes even with ellipsis.
    let huge = "貓".repeat(400); // 1200 bytes
    let capped = layout_text_box(&huge, 200.0, None, size, 1.2, 32, Overflow::Ellipsis, &[], 96.0);
    assert!(capped.utf8.len() <= 1024);
    assert!(capped.utf8.ends_with('…'));
}

#[test]
fn mdl1_v2_version_and_textbox_validator_negative_cases() {
    // List without v2 opcodes stays version 1.
    let mut enc_v1 = Encoder::new(320.0, 160.0, BudgetCfg::WIDGET_VIEW);
    enc_v1.clear(0x0000_00FF);
    let v1_bytes = enc_v1.finish();
    assert_eq!(validate(&v1_bytes, 64 * 1024, 256).unwrap().version, VERSION);

    // List with TEXT_BOX upgrades to version 2; v1-only validator rejects whole list.
    let mut enc_v2 = Encoder::new(320.0, 160.0, BudgetCfg::WIDGET_VIEW);
    assert!(enc_v2.text_box(
        "你好世界",
        0.0,
        0.0,
        24.0,
        60.0,
        TextBoxOpts {
            size: 12.0,
            line_height: 1.25,
            color: 0xFFFF_FFFF,
            align: 3,
            valign: 1,
            weight: 1,
            family: 0,
            overflow: Overflow::Clip,
            max_lines: 32,
            max_size: TEXT_BOX_SIZE_MAX_TEXT_HOST,
            spans: &[InputSpan { from: 0, to: 2, color: 0xFF00_00FF, weight: 3, style: 0b101 }],
        },
    ));
    let v2_bytes = enc_v2.finish();
    assert_eq!(validate(&v2_bytes, 64 * 1024, 256).unwrap().version, VERSION_V2);
    assert_eq!(
        validate_with_max_version(&v2_bytes, 64 * 1024, 256, 1),
        Err(ValidateError::UnsupportedVersion(2))
    );

    // Downgrading header version to 1 while keeping OP_TEXT_BOX must fail validation.
    let mut forged_v1 = v2_bytes.clone();
    forged_v1[4..6].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(validate(&forged_v1, 64 * 1024, 256), Err(ValidateError::UnsupportedVersion(1)));

    // Non-zero flags on OP_TEXT_BOX rejected.
    let mut bad_flags = v2_bytes.clone();
    bad_flags[17] = 1;
    assert_eq!(
        validate(&bad_flags, 64 * 1024, 256),
        Err(ValidateError::BadFlags { opcode: OP_TEXT_BOX, flags: 1 })
    );

    // Non-UTF-8 char boundary in `line_start[1]` (byte 1 inside 3-byte '你') rejected.
    let mut bad_boundary = v2_bytes.clone();
    // Header(16) + op_head(4) + fixed_payload(40) = offset 60; line_start[1] is at 62..64.
    bad_boundary[62..64].copy_from_slice(&1u16.to_le_bytes());
    assert!(matches!(
        validate(&bad_boundary, 64 * 1024, 256),
        Err(ValidateError::BadPayloadSize { opcode: OP_TEXT_BOX, .. })
    ));

    // Unsorted `line_start` rejected.
    let mut unsorted = v2_bytes.clone();
    unsorted[62..64].copy_from_slice(&0u16.to_le_bytes());
    assert!(matches!(
        validate(&unsorted, 64 * 1024, 256),
        Err(ValidateError::BadPayloadSize { opcode: OP_TEXT_BOX, .. })
    ));

    // Out-of-range `size` (< 8.0) rejected.
    let mut bad_size = v2_bytes.clone();
    bad_size[16 + 4 + 16..16 + 4 + 20].copy_from_slice(&4.0f32.to_le_bytes());
    assert!(matches!(
        validate(&bad_size, 64 * 1024, 256),
        Err(ValidateError::BadPayloadSize { opcode: OP_TEXT_BOX, .. })
    ));

    // Non-zero padding byte (`pad0` at payload[35]) rejected.
    let mut bad_pad = v2_bytes.clone();
    bad_pad[16 + 4 + 35] = 1;
    assert!(matches!(
        validate(&bad_pad, 64 * 1024, 256),
        Err(ValidateError::BadPayloadSize { opcode: OP_TEXT_BOX, .. })
    ));
}

#[test]
fn e2e_widget_view_eval_and_canvas_vm_agree_on_textbox_and_metrics() {
    // 1. T1 `deco.widget` (`text` capability): mixed zh-Hant/en/ja literal + textMetrics + textBox + spans.
    let widget_src = r#"@meow 8.0 for deco.widget
cart {
  needs: draw kit text
  sizes: small
}
view small {
  let msg: text = "米米莫Hi，ねこ！"
  let m = draw.textMetrics(msg, 48, {size: 12, lineHeight: 1.25, weight: "regular"})
  draw.textBox(msg, 4, 4, 48, m.z, {
    size: 12,
    lineHeight: 1.25,
    color: kit.ink,
    weight: "regular",
    align: "justify",
    valign: "top",
    overflow: "ellipsis",
    maxLines: 8,
    spans: [{from: 0, to: 3, color: kit.accent, weight: "bold", italic: true, underline: true}]
  })
}
"#;
    let rep = check(widget_src, None);
    assert!(!rep.has_errors(), "widget check errors: {:?}", rep.diagnostics);
    let mut env = meowpuut_script::drawlist::view_eval::ViewEnv::default();
    env.box_w = 160.0;
    env.box_h = 160.0;
    let mdl = bake_view_mdl(
        widget_src,
        None,
        &ParamOverrides::default(),
        Some("small"),
        &env,
        BudgetCfg::WIDGET_VIEW,
    )
    .expect("widget bake_view_mdl")
    .value;
    let (hdr, iter) = OpIter::new_checked(&mdl, 64 * 1024, 256).expect("valid widget MDL1 v2");
    assert_eq!(hdr.version, VERSION_V2);
    let op = iter.into_iter().find(|o| o.opcode == OP_TEXT_BOX).expect("TEXT_BOX op");
    let tb = decode_text_box(op.payload).expect("decode widget TEXT_BOX");
    let expected = measure_text("米米莫Hi，ねこ！", 48.0, 12.0, 1.25, TEXT_BOX_SIZE_MAX_TEXT_HOST);
    assert_eq!(tb.line_starts.len() as u32, expected.line_count);
    assert!(((tb.line_starts.len() as f32) * tb.line_h - expected.total_height).abs() < 1e-4);
    assert_eq!(tb.spans.len(), 1);
    assert_eq!((tb.spans[0].start, tb.spans[0].end, tb.spans[0].style), (0, 9, 0b011));

    // 2. T2 `keyboard.canvas` (MBC1 compile -> verify -> VM): `fmt` with `\n`, `textMetrics`, `textBox`.
    let canvas_src = r#"@meow 8.0 for keyboard.canvas
cart {
  needs: draw kit
  rate: 30
  pads: one
}
state {
  lines: num = 0
  height: num = 0
}
on start {
  let m = draw.textMetrics(fmt("{}\n{}", 1234, 5678), 80, {size: 14, lineHeight: 1.5})
  state.lines = m.y
  state.height = m.z
}
view {
  draw.textBox(fmt("{}\n{}", 1234, 5678), 10, 10, 80, 100, {
    size: 14,
    lineHeight: 1.5,
    color: kit.ink,
    align: "center",
    valign: "middle",
    overflow: "clip",
    spans: [{from: 0, to: 4, color: kit.accent, weight: "bold", strike: true}]
  })
}
"#;
    // Verify ABI stability: draw.textMetrics is fn_id = 3, draw.textWidth remains 0.
    let tm_abi = host_abi::resolve_host(Cap::Draw, DRAW_TEXT_METRICS_FN_ID).expect("textMetrics ABI");
    assert_eq!((tm_abi.fn_id, tm_abi.args, tm_abi.rets), (3, 9, 3));
    assert_eq!(host_abi::resolve_host(Cap::Draw, 0).unwrap().args, 6);

    let policy = Policy {
        host: HostId::KeyboardCanvas,
        granted: HostId::KeyboardCanvas.profile().caps,
    };
    let mbc_bytes = compile_mbc(canvas_src, &policy, &ParamOverrides::default())
        .expect("compile canvas")
        .value;
    let mut vm = Vm::new(&mbc_bytes, &policy, 1).expect("create VM");
    vm.set_env(VmEnv::default()).expect("set env");
    vm.step(VmEvent::Start).expect("vm start");

    let out = vm.render_view(0).expect("render view");
    let (vhdr, viter) = OpIter::new_checked(out.mdl, 64 * 1024, 384).expect("valid VM MDL1 v2");
    assert_eq!(vhdr.version, VERSION_V2);
    let vop = viter.into_iter().find(|o| o.opcode == OP_TEXT_BOX).expect("VM TEXT_BOX op");
    let vtb = decode_text_box(vop.payload).expect("decode VM TEXT_BOX");

    let expected_canvas = measure_text("1234\n5678", 80.0, 14.0, 1.5, TEXT_BOX_SIZE_MAX_CANVAS);
    assert_eq!(expected_canvas.line_count, 2);
    assert_eq!(vtb.line_starts, vec![0, 5]);
    assert_eq!(vtb.text, "1234\n5678");
    assert_eq!(vtb.spans.len(), 1);
    assert_eq!((vtb.spans[0].start, vtb.spans[0].end, vtb.spans[0].style), (0, 4, 0b100));

    // Verify VM `draw.textMetrics` recorded identical line_count & total_height in state[0..2].
    assert_eq!(vm.state()[0], f64::from(expected_canvas.line_count));
    assert!((vm.state()[1] - f64::from(expected_canvas.total_height)).abs() < 1e-4);
}

#[test]
fn g20_hard_invariant_negative_tests_for_textbox() {
    // Hard invariant 1: keyboard hosts never gain free-text literals via textBox / textMetrics.
    let bad_canvas = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit }
view { draw.textBox("secret", 0, 0, 100, 50) }
"#;
    let r1 = check(bad_canvas, None);
    assert!(r1.diagnostics.iter().any(|d| d.code == Code::ECap003), "expected E-CAP-003: {:?}", r1.diagnostics);

    let bad_fmt_letter = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit }
view { draw.textBox(fmt("a\n{}", 1), 0, 0, 100, 50) }
"#;
    let r2 = check(bad_fmt_letter, None);
    assert!(r2.diagnostics.iter().any(|d| d.code == Code::ECap003), "expected E-CAP-003: {:?}", r2.diagnostics);

    // > 8 spans -> E-LIM-004.
    let too_many_spans = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit }
view {
  draw.textBox(L.score, 0, 0, 100, 50, {
    spans: [
      {from: 0, to: 1}, {from: 0, to: 1}, {from: 0, to: 1}, {from: 0, to: 1},
      {from: 0, to: 1}, {from: 0, to: 1}, {from: 0, to: 1}, {from: 0, to: 1},
      {from: 0, to: 1}
    ]
  })
}
"#;
    let r3 = check(too_many_spans, None);
    assert!(r3.diagnostics.iter().any(|d| d.code == Code::ELim004), "expected E-LIM-004: {:?}", r3.diagnostics);

    // `draw.textBox` in `on tick` -> effect error (draws forbidden in handler).
    let draw_in_tick = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit }
on tick { draw.textBox(L.ready, 0, 0, 100, 50) }
view { draw.clear(kit.deck) }
"#;
    let r4 = check(draw_in_tick, None);
    assert!(r4.has_errors() && r4.reached == Phase::Parsed, "expected effect error: {:?}", r4.diagnostics);

    // `draw.textMetrics` in shader -> E-SHD-002.
    let in_shader = r#"@meow 8.0 for keyboard.canvas
cart { needs: draw kit }
fn bg(uv: vec2, t: num) -> color {
  let m = draw.textMetrics(L.ready, 100)
  return rgba(m.x, 0, 0, 1)
}
view {
  draw.shade(0, 0, 100, 100, bg)
}
"#;
    let r5 = check(in_shader, None);
    assert!(r5.diagnostics.iter().any(|d| d.code == Code::EShd002), "expected E-SHD-002: {:?}", r5.diagnostics);

    // Hard invariant 4: MBC1 verifier rejects DRAW 0x4C with span_n = 9 (> 8).
    let bad_mbc = Module {
        lang: LANG,
        cost: COST_TABLE,
        host: HostId::ALL.iter().position(|&h| h == HostId::KeyboardCanvas).unwrap() as u16,
        caps: 0,
        state_slots: 0,
        save_slots: 0,
        save_meta: None,
        max_stack: 128,
        max_depth: 1,
        consts: vec![],
        funcs: vec![Func { start: 0, len: 2, regs: 128, params: 0, rets: 0 }],
        entries: vec![Entry { kind: EntryKind::View, view: 0, func: 0 }],
        code: vec![abc(Op::Draw, 0, OP_TEXT_BOX, 9), abc(Op::Ret, 0, 0, 0)],
        blocks: vec![meowpuut_script::mbc::format::Block { start: 0, fuel: 5 }],
        ext: meowpuut_script::mbc::ExtTable::default(),
    };
    let policy = Policy {
        host: HostId::KeyboardCanvas,
        granted: HostId::KeyboardCanvas.profile().caps,
    };
    let bad_bytes = encode(&bad_mbc);
    let res = verify(&bad_bytes, &policy);
    assert_eq!(res.unwrap_err(), MbcError::DrawOp { pc: 0 });

    // Hard invariant 4: Encoder enforces glyph budget on TEXT_BOX (drops op when over cap).
    let tiny_budget = BudgetCfg { max_bytes: 4096, max_ops: 32, max_area_units: 512, max_glyphs: 3 };
    let mut enc = Encoder::new(320.0, 160.0, tiny_budget);
    assert!(!enc.text_box("12345", 0.0, 0.0, 100.0, 40.0, TextBoxOpts::default()));
    assert_eq!(enc.dropped_ops, 1);

    // G-20 grant-matrix guard: typing_signals hosts never gain live/input caps or T2. `text` is the one grant the
    // owner gave `keyboard.theme` (master plan v2.1, C6 #11): its `view` may write its own words, which the publishing
    // gate reviews (`LANGUAGE.md` §7 step 12); it still has no way to read what is typed.
    for p in &PROFILES {
        if p.typing_signals {
            assert!(p.max_tier <= Tier::T1, "{} exceeded T1", p.id);
            for forbidden in [Cap::Save, Cap::Pads, Cap::Touch, Cap::Sfx, Cap::Haptic, Cap::Time] {
                assert!(!p.caps.contains(forbidden), "{} must not grant {forbidden:?}", p.id);
            }
        }
    }
}
