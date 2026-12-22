//! Acceptance tests for G-08 (`draw.path` + `path.*` + `MDL1` v2 `PATH_EX 0x4B`)
//! and G-20 hard-invariant guards for path drawing (`CANVAS.md` §8.9, `LANGUAGE.md` §6.2, §16.4b, §17.3a).

use meowpuut_script::diag::Code;
use meowpuut_script::drawlist::{
    validate, validate_with_max_version, BudgetCfg, Encoder, OpIter, PathExOpts, ValidateError,
    FLAG_LINEAR_GRAD, OP_PATH_EX, OP_RECT, PATH_CAP_BUTT, PATH_CAP_ROUND, PATH_CAP_SQUARE,
    PATH_FILL_EVENODD, PATH_FILL_NONZERO, PATH_JOIN_BEVEL, PATH_JOIN_MITER, PATH_JOIN_ROUND,
    PATH_VERB_CLOSE, PATH_VERB_CUBIC, PATH_VERB_LINE, PATH_VERB_MOVE, PATH_VERB_QUAD, VERSION,
    VERSION_V2,
};
use meowpuut_script::drawlist::view_eval::{eval_view_into, ViewEnv};
use meowpuut_script::host::{Cap, CapSet, HostId, Tier, PROFILES};
use meowpuut_script::mbc::format::{
    abc, Block, Entry, EntryKind, Func, Op, COST_TABLE, LANG, PATH_DRAW_BEGIN_SOLID, PATH_DRAW_END,
    PATH_DRAW_MOVE,
};
use meowpuut_script::mbc::{compile, encode, verify, MbcError, Module, Policy, Vm};
use meowpuut_script::{check, fold, format, ParamOverrides, Phase};

fn diag_codes(src: &str, host: Option<&str>) -> Vec<Code> {
    check(src, host).diagnostics.iter().map(|d| d.code).collect()
}

fn compile_and_render_canvas(src: &str) -> (Vec<u8>, bool) {
    let mut sink = meowpuut_script::diag::Sink::new();
    let parsed = meowpuut_script::parse(src);
    assert!(!parsed.report.has_errors(), "parse failed: {:?}", parsed.report.diagnostics);
    let file = parsed.file.expect("parsed file");
    let checked = meowpuut_script::check::analyze(&file, src, HostId::KeyboardCanvas, &mut sink).expect("checked");
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let mbc = compile(&checked, &policy).expect("compile mbc");
    let mut vm = Vm::new(&mbc, &policy, 42).expect("vm new");
    let out = vm.render_view(0).expect("render view");
    (out.mdl.to_vec(), out.r_drw_001)
}

#[test]
fn parse_format_and_draws_path_helper_roundtrip() {
    let src = r#"@meow 8.0 for keyboard.canvas

fn addCurve(ox: num, oy: num) {
  path.move(ox, oy)
  path.line(ox + 20, oy)
  path.quad(ox + 30, oy + 10, ox + 20, oy + 20)
  path.cubic(ox + 15, oy + 25, ox + 5, oy + 25, ox, oy + 20)
  path.close()
}

view {
  draw.path(kit.accent, {width: 2, fill: "evenodd", cap: "round", join: "bevel", miter: 6, dash: vec2(4, 2), to: kit.ink, angle: 1.5}) {
    addCurve(10, 10)
  }
}
"#;
    let r = check(src, None);
    assert_eq!(r.reached, Phase::Checked, "{:?}", r.diagnostics);
    assert!(!r.has_errors(), "{:?}", r.diagnostics);

    let f1 = format(src).expect("format 1").value;
    let f2 = format(&f1).expect("format 2").value;
    assert_eq!(f1, f2, "formatter must be idempotent for draw.path");

    // Static cost: draw.path header (8) + 1 draw op, plus move(4)+line(4)+quad(6)+cubic(8)+close(2) = 24 verb fuel
    let view_bound = &r.checked.expect("checked").bounds[0];
    assert_eq!(view_bound.draw_ops.unwrap().worst, 1, "draw.path counts as 1 draw op");
    assert!(view_bound.fuel.worst >= 8 + 4 + 4 + 6 + 8 + 2);
}

#[test]
fn effects_draws_path_and_e_eff_008() {
    // 1. path.* outside draw.path in view
    let s1 = "@meow 8.0 for keyboard.canvas\nview {\n  path.move(1, 2)\n}\n";
    assert!(diag_codes(s1, None).contains(&Code::EEff008));

    // 2. path.* in on tick
    let s2 = "@meow 8.0 for keyboard.canvas\non tick {\n  path.move(1, 2)\n}\nview {\n  draw.clear(kit.deck)\n}\n";
    assert!(diag_codes(s2, None).contains(&Code::EEff008));

    // 3. draw.rect inside draw.path
    let s3 = "@meow 8.0 for keyboard.canvas\nview {\n  draw.path(kit.ink) {\n    path.move(0, 0)\n    draw.rect(0, 0, 10, 10, kit.ink)\n  }\n}\n";
    assert!(diag_codes(s3, None).contains(&Code::EEff008));

    // 4. Nested draw.path inside draw.path
    let s4 = "@meow 8.0 for keyboard.canvas\nview {\n  draw.path(kit.ink) {\n    draw.path(kit.accent) {\n      path.move(0, 0)\n    }\n  }\n}\n";
    assert!(diag_codes(s4, None).contains(&Code::EEff008));

    // 5. draws helper called inside draw.path
    let s5 = "@meow 8.0 for keyboard.canvas\nfn box2() {\n  draw.rect(0, 0, 5, 5, kit.ink)\n}\nview {\n  draw.path(kit.ink) {\n    box2()\n  }\n}\n";
    assert!(diag_codes(s5, None).contains(&Code::EEff008));

    // 6. draws(path) helper called directly in view outside draw.path
    let s6 = "@meow 8.0 for keyboard.canvas\nfn seg() {\n  path.move(0, 0)\n}\nview {\n  seg()\n}\n";
    assert!(diag_codes(s6, None).contains(&Code::EEff008));

    // 7. Helper mixing path.* and draw.*
    let s7 = "@meow 8.0 for keyboard.canvas\nfn mix() {\n  path.move(0, 0)\n  draw.rect(0, 0, 5, 5, kit.ink)\n}\nview {\n  draw.clear(kit.deck)\n}\n";
    assert!(diag_codes(s7, None).contains(&Code::EEff008));

    // 8. Helper mixing path.* and state write -> E-EFF-002
    let s8 = "@meow 8.0 for keyboard.canvas\nstate { n: num = 0 }\nfn bad() {\n  state.n += 1\n  path.move(0, 0)\n}\nview {\n  draw.clear(kit.deck)\n}\n";
    assert!(diag_codes(s8, None).contains(&Code::EEff002));
}

#[test]
fn golden_path_ex_all_verbs_caps_joins_fill_dash_grad_and_vm_t1_parity() {
    let src = r#"@meow 8.0 for keyboard.canvas

view {
  // 1. M/L/Q/C/Z fill nonzero
  draw.path(#FF0000FF, {fill: "nonzero"}) {
    path.move(10, 10)
    path.line(40, 10)
    path.quad(50, 25, 40, 40)
    path.cubic(30, 50, 20, 50, 10, 40)
    path.close()
  }
  // 2. fill evenodd + linear gradient
  draw.path(#00FF00FF, {fill: "evenodd", to: #0000FFFF, angle: 0.5}) {
    path.move(60, 10)
    path.line(90, 10)
    path.line(90, 40)
    path.close()
  }
  // 3..11: 3 caps x 3 joins + dash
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
    let (vm_mdl, r_drw) = compile_and_render_canvas(src);
    assert!(!r_drw);

    let (hdr, iter) = OpIter::new_checked(&vm_mdl, 64 * 1024, 384).expect("valid v2 MDL1");
    assert_eq!(hdr.version, VERSION_V2);
    assert_eq!(hdr.op_count, 5);
    assert_eq!(
        validate_with_max_version(&vm_mdl, 64 * 1024, 384, VERSION),
        Err(ValidateError::UnsupportedVersion(VERSION_V2)),
        "v1-only replayer must reject v2 MDL1"
    );

    let ops: Vec<_> = iter.collect();
    // Op 0: M/L/Q/C/Z, nonzero fill, 5 verbs, 7 points (1+1+2+3+0), no grad
    assert_eq!(ops[0].opcode, OP_PATH_EX);
    assert_eq!(ops[0].flags, 0);
    assert_eq!(u32::from_le_bytes(ops[0].payload[0..4].try_into().unwrap()), 0xFF0000FF);
    assert_eq!(f32::from_le_bytes(ops[0].payload[4..8].try_into().unwrap()), 0.0);
    assert_eq!(ops[0].payload[8], PATH_FILL_NONZERO);
    assert_eq!(u16::from_le_bytes(ops[0].payload[24..26].try_into().unwrap()), 5);
    assert_eq!(u16::from_le_bytes(ops[0].payload[26..28].try_into().unwrap()), 7);
    assert_eq!(
        &ops[0].payload[28..33],
        &[PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_QUAD, PATH_VERB_CUBIC, PATH_VERB_CLOSE]
    );
    assert_eq!(&ops[0].payload[33..36], &[0, 0, 0], "verb padding must be zero");

    // Op 1: evenodd + linear grad
    assert_eq!(ops[1].flags, FLAG_LINEAR_GRAD);
    assert_eq!(ops[1].payload[8], PATH_FILL_EVENODD);

    // Op 2: butt + miter + dashed(6,3)
    assert_eq!(ops[2].payload[9..12], [PATH_CAP_BUTT, PATH_JOIN_MITER, 1]);
    assert_eq!(f32::from_le_bytes(ops[2].payload[12..16].try_into().unwrap()), 2.0);
    assert_eq!(f32::from_le_bytes(ops[2].payload[16..20].try_into().unwrap()), 6.0);
    assert_eq!(f32::from_le_bytes(ops[2].payload[20..24].try_into().unwrap()), 3.0);

    // Op 3: round + round + solid (dash 0,0)
    assert_eq!(ops[3].payload[9..12], [PATH_CAP_ROUND, PATH_JOIN_ROUND, 0]);
    // Op 4: square + bevel + miter 9
    assert_eq!(ops[4].payload[9..12], [PATH_CAP_SQUARE, PATH_JOIN_BEVEL, 0]);
    assert_eq!(f32::from_le_bytes(ops[4].payload[12..16].try_into().unwrap()), 9.0);

    // T1 view_eval produces byte-identical MDL1 for the exact same view!
    let mut sink = meowpuut_script::diag::Sink::new();
    let parsed = meowpuut_script::parse(src);
    let file = parsed.file.unwrap();
    let checked = meowpuut_script::check::analyze(&file, src, HostId::KeyboardCanvas, &mut sink).unwrap();
    let folded = fold::constants(&checked, &ParamOverrides::default(), &mut sink).unwrap();
    let env = ViewEnv { box_w: 320.0, box_h: 160.0, ..ViewEnv::default() };
    let enc = Encoder::new(320.0, 160.0, BudgetCfg::WIDGET_VIEW);
    let (enc, _) = eval_view_into(&checked, &folded, None, &env, enc, 40_000).unwrap();
    let t1_mdl = enc.finish();
    assert_eq!(vm_mdl, t1_mdl, "VM and T1 view_eval must emit byte-identical PATH_EX MDL1");
}

#[test]
fn first_verb_not_move_drops_only_that_op_with_r_drw_001() {
    let src = r#"@meow 8.0 for keyboard.canvas
view {
  draw.rect(0, 0, 20, 20, kit.deck)
  draw.path(kit.accent) {
    path.line(10, 10)
    path.line(20, 20)
  }
  draw.path(kit.ink) {
    path.move(5, 5)
    path.line(15, 15)
  }
}
"#;
    let (mdl, r_drw) = compile_and_render_canvas(src);
    assert!(r_drw, "first verb != move must flag R-DRW-001");
    let (hdr, iter) = OpIter::new_checked(&mdl, 64 * 1024, 384).expect("valid MDL1");
    assert_eq!(hdr.op_count, 2, "only the bad path op is dropped; rect and good path survive");
    let opcodes: Vec<u8> = iter.map(|o| o.opcode).collect();
    assert_eq!(opcodes, vec![OP_RECT, OP_PATH_EX]);
}

#[test]
fn validator_rejects_verb_point_mismatch_bad_first_verb_and_v1_header() {
    let mut enc = Encoder::new(320.0, 160.0, BudgetCfg::WIDGET_VIEW);
    assert!(enc.path_ex(
        0xFFFFFFFF,
        PathExOpts::default(),
        &[PATH_VERB_MOVE, PATH_VERB_LINE],
        &[(0.0, 0.0), (10.0, 10.0)],
    ));
    let good = enc.finish();
    assert!(validate(&good, 64 * 1024, 384).is_ok());

    // 1. Verb/point mismatch: change second verb from LINE(1 pt) to QUAD(2 pts) without adding a point
    let mut bad_mismatch = good.clone();
    bad_mismatch[16 + 4 + 28 + 1] = PATH_VERB_QUAD;
    assert!(validate(&bad_mismatch, 64 * 1024, 384).is_err(), "verb/point mismatch must reject list");

    // 2. First verb not move: change first verb from MOVE to LINE
    let mut bad_first = good.clone();
    bad_first[16 + 4 + 28] = PATH_VERB_LINE;
    assert!(validate(&bad_first, 64 * 1024, 384).is_err(), "first verb != M must reject list");

    // 3. PATH_EX in a version=1 header -> rejected
    let mut bad_ver = good.clone();
    bad_ver[4..6].copy_from_slice(&VERSION.to_le_bytes());
    assert_eq!(validate(&bad_ver, 64 * 1024, 384), Err(ValidateError::UnsupportedVersion(VERSION)));

    // 4. Plain v1 list without PATH_EX stays version 1
    let mut v1_enc = Encoder::new(320.0, 160.0, BudgetCfg::WIDGET_VIEW);
    v1_enc.clear(0x000000FF);
    let v1_bytes = v1_enc.finish();
    assert_eq!(validate(&v1_bytes, 64 * 1024, 384).unwrap().version, VERSION);
}

#[test]
fn path_caps_truncate_gracefully_and_keep_collected_prefix() {
    // Host cap: deco.island allows 1024 path points/view; test 1200 LINEs -> capped cleanly to 1024 points (1024 verbs)
    let mut enc = Encoder::new(170.0, 60.0, BudgetCfg::WIDGET_VIEW);
    enc.set_max_path_points(HostId::DecoIsland.profile().budgets.path_points);
    let mut verbs = vec![PATH_VERB_MOVE];
    let mut pts = vec![(1.0, 1.0)];
    for i in 1..1200 {
        verbs.push(PATH_VERB_LINE);
        pts.push((i as f32 * 0.1, 2.0));
    }
    assert!(enc.path_ex(0xFFFFFFFF, PathExOpts::default(), &verbs, &pts));
    let bytes = enc.finish();
    let (_, mut iter) = OpIter::new_checked(&bytes, 64 * 1024, 384).expect("capped path must stay valid");
    let op = iter.next().unwrap();
    let v_cnt = u16::from_le_bytes(op.payload[24..26].try_into().unwrap());
    let p_cnt = u16::from_le_bytes(op.payload[26..28].try_into().unwrap());
    assert_eq!(v_cnt, 1024);
    assert_eq!(p_cnt, 1024);
}

#[test]
fn g20_hard_invariants_for_paths() {
    // Invariant 1 & 2: typing_signals hosts stay <= T1 and never gain live/input/save/sfx/haptic caps
    let forbidden = CapSet::of(&[Cap::Save, Cap::Pads, Cap::Touch, Cap::Sfx, Cap::Haptic]);
    for p in &PROFILES {
        if p.typing_signals {
            assert!(p.max_tier <= Tier::T1);
            assert!(p.caps.is_subset_of(p.caps.minus(forbidden)));
        }
    }
    // Invariant 4: MBC1 verifier rejects DRAW 0x4B reachable from a non-view entry (E-MBC-026)
    let bad_mbc = Module {
        lang: LANG,
        cost: COST_TABLE,
        host: HostId::ALL.iter().position(|h| *h == HostId::KeyboardCanvas).unwrap() as u16,
        caps: 1u32 << (Cap::Draw as u32),
        consts: vec![],
        funcs: vec![Func { start: 0, len: 4, regs: 16, params: 0, rets: 0 }],
        entries: vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }],
        code: vec![
            abc(Op::Draw, 0, OP_PATH_EX, PATH_DRAW_BEGIN_SOLID),
            abc(Op::Draw, 0, OP_PATH_EX, PATH_DRAW_MOVE),
            abc(Op::Draw, 0, OP_PATH_EX, PATH_DRAW_END),
            abc(Op::Ret, 0, 0, 0),
        ],
        blocks: vec![Block { start: 0, fuel: 13 }],
        ext: meowpuut_script::mbc::ExtTable::default(),
        state_slots: 0,
        save_slots: 0,
        save_meta: None,
        max_stack: 16,
        max_depth: 1,
    };
    let bytes = encode(&bad_mbc);
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    assert!(matches!(verify(&bytes, &policy), Err(MbcError::DrawOutsideView { .. })));

    // Verifier rejects DRAW 0x4B when host policy does not grant Cap::Draw (E-MBC-024)
    let no_draw = Policy { host: HostId::KeyboardCanvas, granted: CapSet::EMPTY };
    assert!(matches!(verify(&bytes, &no_draw), Err(MbcError::CapNotGranted { .. })));
}
