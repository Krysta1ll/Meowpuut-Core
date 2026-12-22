//! G-06 (`draw.blend` 0..=15) acceptance tests & G-20 hard-invariant negative guards.

use meowpuut_script::diag::Code;
use meowpuut_script::drawlist::{
    validate, validate_with_max_version, BlendMode, BudgetCfg, Encoder, OpIter, ValidateError,
    OP_BLEND_MODE, OP_CLEAR, OP_RECT, VERSION, VERSION_V2,
};
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::format::{
    abc, abx, encode, Block, Const, Entry, EntryKind, Func, Module, Op, COST_TABLE, LANG,
};
use meowpuut_script::mbc::{verify, MbcError, Policy, Vm, VmEvent};
use meowpuut_script::{check, compile_mbc, ParamOverrides};

#[test]
fn frontend_blend_modes_scoping_and_placement() {
    // All 16 normative modes check clean on keyboard.canvas and keyboard.theme.
    let mut all_modes = String::from("@meow 8.0 for keyboard.canvas\nview {\n  draw.push()\n");
    for mode in BlendMode::ALL {
        all_modes.push_str(&format!("  draw.blend(\"{}\")\n", mode.name()));
    }
    all_modes.push_str("  draw.rect(0, 0, 10, 10, rgb(1, 0, 0))\n  draw.pop()\n}\n");
    let rep = check(&all_modes, None);
    assert!(!rep.has_errors(), "all 16 modes should check clean: {:?}", rep.diagnostics);

    let theme = "@meow 8.0 for keyboard.theme\nview backdrop {\n  draw.push()\n  draw.blend(\"multiply\")\n  draw.rect(0, 0, 10, 10, rgb(1, 0, 0))\n  draw.pop()\n}\n";
    let rep = check(theme, None);
    assert!(!rep.has_errors(), "keyboard.theme allows draw.blend: {:?}", rep.diagnostics);

    // Invalid blend mode name rejected with E-TYP-006.
    let bad_name = "@meow 8.0 for keyboard.canvas\nview {\n  draw.push()\n  draw.blend(\"srcOver\")\n  draw.pop()\n}\n";
    assert!(check(bad_name, None).diagnostics.iter().any(|d| d.code == Code::ETyp006));

    // Outside draw.push() -> E-EFF-006 (direct and via helper fn).
    let outside = "@meow 8.0 for keyboard.canvas\nview {\n  draw.blend(\"multiply\")\n}\n";
    assert!(check(outside, None).diagnostics.iter().any(|d| d.code == Code::EEff006));

    let via_fn = "@meow 8.0 for keyboard.canvas\nfn setBlend() {\n  draw.blend(\"screen\")\n}\nview {\n  setBlend()\n}\n";
    assert!(check(via_fn, None).diagnostics.iter().any(|d| d.code == Code::EEff006));

    // Inside on tick -> E-EFF-003.
    let in_tick = "@meow 8.0 for keyboard.canvas\non tick {\n  draw.push()\n  draw.blend(\"add\")\n  draw.pop()\n}\nview {\n  draw.clear(rgb(0, 0, 0))\n}\n";
    assert!(check(in_tick, None).diagnostics.iter().any(|d| d.code == Code::EEff003));
}

#[test]
fn blend_math_golden_all_16_modes_and_edge_cases() {
    let approx = |a: [f32; 4], b: [f32; 4], name: &str| {
        for i in 0..4 {
            assert!((a[i] - b[i]).abs() <= 1e-4, "{name}[{i}]: got {} expected {}", a[i], b[i]);
        }
    };
    // Opaque dst = (0.4, 0.2, 0.8, 1.0), opaque src = (0.6, 0.8, 0.25, 1.0)
    let d = [0.4f32, 0.2, 0.8, 1.0];
    let s = [0.6f32, 0.8, 0.25, 1.0];
    approx(BlendMode::SrcOver.composite(s, d, 1.0), s, "normal");
    approx(BlendMode::Clear.composite(s, d, 0.5), [0.2, 0.1, 0.4, 0.5], "clear");
    approx(BlendMode::PlusLighter.composite(s, d, 1.0), [1.0, 1.0, 1.0, 1.0], "add");
    approx(BlendMode::DstOut.composite([0.3, 0.1, 0.2, 0.5], d, 1.0), [0.2, 0.1, 0.4, 0.5], "erase");
    approx(BlendMode::Multiply.composite(s, d, 1.0), [0.24, 0.16, 0.20, 1.0], "multiply");
    approx(BlendMode::Screen.composite(s, d, 1.0), [0.76, 0.84, 0.85, 1.0], "screen");
    // overlay: cd<=0.5 -> 2*cd*cs; cd>0.5 -> 1 - 2*(1-cd)*(1-cs)
    approx(BlendMode::Overlay.composite(s, d, 1.0), [0.48, 0.32, 0.70, 1.0], "overlay");
    approx(BlendMode::Darken.composite(s, d, 1.0), [0.4, 0.2, 0.25, 1.0], "darken");
    approx(BlendMode::Lighten.composite(s, d, 1.0), [0.6, 0.8, 0.8, 1.0], "lighten");
    // dodge: 0.4/(1-0.6)=1.0, 0.2/(1-0.8)=1.0, 0.8/(1-0.25)=1.0(clamped); plus cd==0 -> 0, cs==1 -> 1
    approx(BlendMode::Dodge.composite(s, d, 1.0), [1.0, 1.0, 1.0, 1.0], "dodge");
    approx(BlendMode::Dodge.composite([1.0, 1.0, 0.5, 1.0], [0.0, 0.3, 0.2, 1.0], 1.0), [0.0, 1.0, 0.4, 1.0], "dodge-edge");
    // burn: 1-(0.6/0.6)=0.0, 1-(0.8/0.8)=0.0, 1-min(1,0.2/0.25)=0.2; plus cd==1 -> 1, cs==0 -> 0
    approx(BlendMode::Burn.composite(s, d, 1.0), [0.0, 0.0, 0.2, 1.0], "burn");
    approx(BlendMode::Burn.composite([0.0, 0.0, 0.5, 1.0], [1.0, 0.5, 0.8, 1.0], 1.0), [1.0, 0.0, 0.6, 1.0], "burn-edge");
    // hardLight: cs>0.5 -> 1-2*(1-cd)*(1-cs), cs<=0.5 -> 2*cd*cs
    approx(BlendMode::HardLight.composite(s, d, 1.0), [0.52, 0.68, 0.40, 1.0], "hardLight");
    // softLight: cs=0.6(>0.5), cd=0.4(>0.25) -> 0.4 + 0.2*(sqrt(0.4)-0.4); cd=0.2(<=0.25) -> D(0.2)=0.348, 0.2+0.6*0.148=0.2888; cs=0.25(<=0.5), cd=0.8 -> 0.8 - 0.5*0.8*0.2 = 0.72
    let sl0 = 0.4 + 0.2 * (0.4f32.sqrt() - 0.4);
    let sl1 = 0.2 + 0.6 * ((((16.0 * 0.2 - 12.0) * 0.2 + 4.0) * 0.2) - 0.2);
    let sl2 = 0.8 - 0.5 * 0.8 * 0.2;
    approx(BlendMode::SoftLight.composite(s, d, 1.0), [sl0, sl1, sl2, 1.0], "softLight");
    approx(BlendMode::Difference.composite(s, d, 1.0), [0.2, 0.6, 0.55, 1.0], "difference");
    approx(BlendMode::Exclusion.composite(s, d, 1.0), [0.52, 0.68, 0.65, 1.0], "exclusion");
    approx(BlendMode::Mask.composite([0.3, 0.3, 0.3, 0.5], d, 1.0), [0.2, 0.1, 0.4, 0.5], "mask");

    // Semi-transparent composite check: out = (1-as)*d + (1-ad)*s + as*ad*B(Cd,Cs), a = as+ad-as*ad
    let s_half = [0.5, 0.0, 0.0, 0.5]; // straight (1,0,0) @ a=0.5
    let d_half = [0.0, 0.5, 0.0, 0.5]; // straight (0,1,0) @ a=0.5
    // Difference: B((0,1,0),(1,0,0)) = (1,1,0) -> out_r = 0.5*0 + 0.5*0.5 + 0.25*1 = 0.5, out_g = 0.5*0.5 + 0 + 0.25*1 = 0.5, a = 0.75
    approx(BlendMode::Difference.composite(s_half, d_half, 1.0), [0.5, 0.5, 0.0, 0.75], "diff-translucent");
}

#[test]
fn mdl1_v1_v2_header_validation_and_area_x2() {
    // v1 modes (0..=3) keep header version = 1.
    let mut e1 = Encoder::new(320.0, 160.0, BudgetCfg::WIDGET_VIEW);
    for mode in [BlendMode::SrcOver, BlendMode::Clear, BlendMode::PlusLighter, BlendMode::DstOut] {
        assert!(e1.push());
        assert!(e1.blend_mode(mode));
        assert!(e1.rect(0.0, 0.0, 10.0, 10.0, 0xFFFF_FFFF, Default::default()));
        assert!(e1.pop());
    }
    let b1 = e1.finish();
    assert_eq!(validate_with_max_version(&b1, 32 * 1024, 256, VERSION).unwrap().version, VERSION);

    // v2 mode (>= 4) upgrades header to version = 2; v1-only replayer rejects -> poster fallback.
    let mut e2 = Encoder::new(320.0, 160.0, BudgetCfg::WIDGET_VIEW);
    assert!(e2.push());
    assert!(e2.blend_mode(BlendMode::Multiply));
    assert!(e2.rect(0.0, 0.0, 10.0, 10.0, 0xFFFF_FFFF, Default::default()));
    assert!(e2.pop());
    let b2 = e2.finish();
    assert_eq!(validate(&b2, 32 * 1024, 256).unwrap().version, VERSION_V2);
    assert_eq!(
        validate_with_max_version(&b2, 32 * 1024, 256, VERSION),
        Err(ValidateError::UnsupportedVersion(VERSION_V2))
    );

    // Smuggling mode >= 4 inside a v1 header is rejected.
    let mut smuggled = b2.clone();
    smuggled[4..6].copy_from_slice(&VERSION.to_le_bytes());
    assert_eq!(validate(&smuggled, 32 * 1024, 256), Err(ValidateError::UnsupportedVersion(VERSION_V2)));

    // Invalid mode (16) and nonzero pad rejected.
    let mut bad_mode = b2.clone();
    bad_mode[16 + 4 + 4] = 16; // PUSH (4B) + BLEND_MODE header (4B) -> mode byte
    assert!(matches!(validate(&bad_mode, 32 * 1024, 256), Err(ValidateError::BadPayloadSize { opcode: OP_BLEND_MODE, .. })));
    let mut bad_pad = b2.clone();
    bad_pad[16 + 4 + 5] = 1;
    assert!(matches!(validate(&bad_pad, 32 * 1024, 256), Err(ValidateError::BadPayloadSize { opcode: OP_BLEND_MODE, .. })));

    // Area x2 rule: full canvas = 64 units; under mode >= 4 it costs 128 units; returns to 64 after pop.
    let tight = BudgetCfg { max_bytes: 4096, max_ops: 64, max_area_units: 192, max_glyphs: 0 };
    let mut ea = Encoder::new(320.0, 160.0, tight);
    assert!(ea.push());
    assert!(ea.blend_mode(BlendMode::Difference));
    assert!(ea.rect(0.0, 0.0, 320.0, 160.0, 0xFFFF_FFFF, Default::default())); // 128 units
    assert!(!ea.rect(0.0, 0.0, 320.0, 160.0, 0xFFFF_FFFF, Default::default())); // +128 = 256 > 192 -> dropped
    assert_eq!(ea.dropped_area, 1);
    assert!(ea.pop());
    assert!(ea.rect(0.0, 0.0, 320.0, 160.0, 0xFFFF_FFFF, Default::default())); // +64 = 192 <= 192 -> fits!
    let _ = validate(&ea.finish(), 4096, 64).unwrap();
}

#[test]
fn vm_all_16_modes_area_x2_and_g20_negative_guards() {
    let mut src = String::from("@meow 8.0 for keyboard.canvas\nstate { idx: num = 0 }\non tick { state.idx += 1 }\nview {\n  draw.clear(rgb(0.2, 0.4, 0.6))\n");
    for mode in BlendMode::ALL {
        src.push_str(&format!(
            "  draw.push()\n  draw.blend(\"{}\")\n  draw.rect(0, 0, 10, 10, rgb(0.8, 0.3, 0.5))\n  draw.pop()\n",
            mode.name()
        ));
    }
    // Dynamic enum variable path.
    src.push_str("  let dynMode = state.idx > 0 ? \"exclusion\" : \"multiply\"\n  draw.push()\n  draw.blend(dynMode)\n  draw.rect(0, 0, 8, 8, rgb(1, 1, 1))\n  draw.pop()\n}\n");
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let compiled = compile_mbc(&src, &policy, &ParamOverrides::default())
        .unwrap_or_else(|r| panic!("{}", r.render(&src)));
    let mut vm = Vm::new(&compiled.value, &policy, 1).unwrap();
    vm.step(VmEvent::Tick).unwrap();
    let out = vm.render_view(0).unwrap();
    let (hdr, iter) = OpIter::new_checked(out.mdl, 64 * 1024, 384).unwrap();
    assert_eq!(hdr.version, VERSION_V2);
    let modes: Vec<u8> = iter.filter(|op| op.opcode == OP_BLEND_MODE).map(|op| op.payload[0]).collect();
    let mut expected: Vec<u8> = (0..16).collect();
    expected.push(BlendMode::Exclusion as u8);
    assert_eq!(modes, expected);

    // VM area x2 check: a full-view clear = 64 units, each full-view multiply rect = 2*64; one rect more than the host's budget holds is dropped.
    let budget = HostId::KeyboardCanvas.profile().budgets.area_units.expect("canvas area budget");
    let fits = ((budget - 64) / 128) as usize;
    let mut area_src = String::from("@meow 8.0 for keyboard.canvas\nview {\n  draw.clear(rgb(0, 0, 0))\n  draw.push()\n  draw.blend(\"multiply\")\n");
    for _ in 0..=fits {
        area_src.push_str("  draw.rect(0, 0, 320, 160, rgb(1, 1, 1))\n");
    }
    area_src.push_str("  draw.pop()\n}\n");
    let compiled2 = compile_mbc(&area_src, &policy, &ParamOverrides::default())
        .unwrap_or_else(|r| panic!("{}", r.render(&area_src)));
    let mut vm2 = Vm::new(&compiled2.value, &policy, 1).unwrap();
    let out2 = vm2.render_view(0).unwrap();
    assert!(out2.dropped_area);
    let (_, iter2) = OpIter::new_checked(out2.mdl, 64 * 1024, 1024).unwrap();
    assert_eq!(iter2.filter(|op| op.opcode == OP_RECT).count(), fits);

    // G-20 negative guard: DRAW 0x47 with c != 0 -> E-MBC-027; outside view -> E-MBC-026; without Cap::Draw -> E-MBC-024.
    let make_mod = |c: u8, in_tick: bool| -> Module {
        let code = vec![
            abx(Op::LoadI, 0, 4),
            abc(Op::Draw, 0, OP_BLEND_MODE, c),
            abc(Op::Ret, 0, 0, 0),
        ];
        Module {
            lang: LANG,
            cost: COST_TABLE,
            host: HostId::ALL.iter().position(|h| *h == HostId::KeyboardCanvas).unwrap() as u16,
            caps: 0,
            state_slots: 0,
            save_slots: 0,
            save_meta: None,
            max_stack: 1,
            max_depth: 1,
            consts: vec![Const::Num(0.0)],
            funcs: vec![Func { start: 0, len: 3, regs: 1, params: 0, rets: 0 }],
            entries: vec![Entry { kind: if in_tick { EntryKind::Tick } else { EntryKind::View }, view: 0, func: 0 }],
            code,
            blocks: vec![Block { start: 0, fuel: 6 }],
            ext: meowpuut_script::mbc::ExtTable::default(),
        }
    };
    assert_eq!(verify(&encode(&make_mod(1, false)), &policy).unwrap_err().code(), "E-MBC-027");
    assert_eq!(verify(&encode(&make_mod(0, true)), &policy).unwrap_err().code(), "E-MBC-026");
    let no_draw = Policy { host: HostId::KeyboardCanvas, granted: CapSet::EMPTY };
    assert_eq!(verify(&encode(&make_mod(0, false)), &no_draw).unwrap_err(), MbcError::CapNotGranted { pc: 1, cap: Cap::Draw as u8 });
}

#[test]
fn flicker_limiter_catches_and_clamps_difference_and_add_strobes_post_compositing() {
    // T-27 + "difference" strobe corpus: canvas clears white every frame, then draws white
    // under `draw.blend("difference")` on odd ticks (composited result alternates white <-> black).
    let diff_src = r#"@meow 8.0 for keyboard.canvas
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
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let compiled = compile_mbc(diff_src, &policy, &ParamOverrides::default())
        .unwrap_or_else(|r| panic!("{}", r.render(diff_src)));
    let mut vm = Vm::new(&compiled.value, &policy, 9).unwrap();

    let mut saw_clamped = false;
    let mut prev_marker_x = 0.0f32;
    for step in 1..=20 {
        vm.step(VmEvent::Tick).unwrap();
        let out = vm.render_view(0).unwrap();
        let (_, iter) = OpIter::new_checked(out.mdl, 64 * 1024, 384).unwrap();
        // Replay center pixel using normative BlendMode::composite to prove post-compositing clamp!
        let mut px = [0.0f32; 4];
        let mut blend = BlendMode::SrcOver;
        let mut last_rect_x = 0.0f32;
        for op in iter {
            match op.opcode {
                OP_CLEAR => {
                    let c = u32::from_le_bytes(op.payload[0..4].try_into().unwrap());
                    let a = (c & 0xFF) as f32 / 255.0;
                    px = [
                        ((c >> 24) & 0xFF) as f32 / 255.0 * a,
                        ((c >> 16) & 0xFF) as f32 / 255.0 * a,
                        ((c >> 8) & 0xFF) as f32 / 255.0 * a,
                        a,
                    ];
                }
                OP_BLEND_MODE => blend = BlendMode::from_u8(op.payload[0]).unwrap(),
                0x11 => blend = BlendMode::SrcOver,
                OP_RECT => {
                    let x = f32::from_le_bytes(op.payload[0..4].try_into().unwrap());
                    let w = f32::from_le_bytes(op.payload[8..12].try_into().unwrap());
                    last_rect_x = x;
                    if w >= 300.0 {
                        let c = u32::from_le_bytes(op.payload[16..20].try_into().unwrap());
                        let a = (c & 0xFF) as f32 / 255.0;
                        let s = [
                            ((c >> 24) & 0xFF) as f32 / 255.0 * a,
                            ((c >> 16) & 0xFF) as f32 / 255.0 * a,
                            ((c >> 8) & 0xFF) as f32 / 255.0 * a,
                            a,
                        ];
                        px = blend.composite(s, px, 1.0);
                    }
                }
                _ => {}
            }
        }
        assert_eq!(last_rect_x, (step as f32) * 2.0);
        assert!(last_rect_x > prev_marker_x);
        prev_marker_x = last_rect_x;
        if out.flash_clamped {
            saw_clamped = true;
            // Must NOT drop to pure black (< 0.1) on clamped difference strobe frame!
            assert!(px[0] > 0.5, "clamped difference frame must stay bright post-compositing, got {px:?}");
        }
    }
    assert!(saw_clamped, "difference 15 Hz strobe must trigger post-compositing flicker clamp");

    // Also verify "add" strobe triggers post-compositing clamp.
    let add_src = r#"@meow 8.0 for keyboard.canvas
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
    let compiled_add = compile_mbc(add_src, &policy, &ParamOverrides::default())
        .unwrap_or_else(|r| panic!("{}", r.render(add_src)));
    let mut vm_add = Vm::new(&compiled_add.value, &policy, 9).unwrap();
    let mut add_clamped = false;
    for _ in 0..20 {
        vm_add.step(VmEvent::Tick).unwrap();
        if vm_add.render_view(0).unwrap().flash_clamped {
            add_clamped = true;
        }
    }
    assert!(add_clamped, "add 15 Hz strobe must trigger post-compositing flicker clamp");
}

#[test]
fn flicker_clear_scope_downgrade_clamps_every_patch_of_the_scope() {
    // Regression: one `blend("clear")` scope, two saturated-red rects. The left one clears over a
    // black band (passes), the right one clears over white (strobes) and downgrades the shared
    // BLEND_MODE byte to SrcOver — the left one must then be neutralised too, not painted red.
    let src = r#"@meow 8.0 for keyboard.canvas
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
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let compiled = compile_mbc(src, &policy, &ParamOverrides::default()).unwrap_or_else(|r| panic!("{}", r.render(src)));
    let mut vm = Vm::new(&compiled.value, &policy, 9).unwrap();
    let mut saw_clamped = false;
    for _ in 0..20 {
        vm.step(VmEvent::Tick).unwrap();
        let out = vm.render_view(0).unwrap();
        validate(out.mdl, 64 * 1024, 384).unwrap();
        if !out.flash_clamped {
            continue;
        }
        saw_clamped = true;
        let (_, iter) = OpIter::new_checked(out.mdl, 64 * 1024, 384).unwrap();
        for op in iter.filter(|op| op.opcode == OP_RECT) {
            let c = u32::from_le_bytes(op.payload[16..20].try_into().unwrap());
            assert_ne!(c, 0xFF00_00FF, "unclamped saturated red escaped the clear-scope downgrade");
        }
    }
    assert!(saw_clamped, "clear strobe must trigger the flicker clamp");
}
