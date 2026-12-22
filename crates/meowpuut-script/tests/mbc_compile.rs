//! Integration tests for `mbc::compile` and `mbc::host_abi` (L4a step 2).

use std::collections::BTreeSet;

use meowpuut_script::check;
use meowpuut_script::diag::Sink;
use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::format::{decode, EntryKind, Op, Word};
use meowpuut_script::mbc::host_abi::{self, HostTarget, PHRASE_FN_BASE};
use meowpuut_script::mbc::{compile, compile_with_params, verify, CompileError, Policy};
use meowpuut_script::{parse, ParamOverrides, ParamValue};

fn compile_checked_source(source: &str, host: HostId, granted: CapSet) -> Vec<u8> {
    let parsed = parse(source);
    assert!(!parsed.report.has_errors(), "parse errors: {:?}", parsed.report.diagnostics);
    let file = parsed.file.as_ref().expect("parsed AST");
    let mut sink = Sink::new();
    let checked = check::analyze(file, source, host, &mut sink).expect("typecheck passed");
    let _bounds = meowpuut_script::bound::analyze(&checked, &mut sink);
    let (diags, _) = sink.finish();
    assert!(
        diags.iter().all(|d| d.severity() != meowpuut_script::Severity::Error),
        "check/bound errors: {diags:?}"
    );
    let policy = Policy { host, granted };
    let bytes = compile(&checked, &policy).expect("MBC1 compile succeeded");
    let verified = verify(&bytes, &policy).expect("mbc::verify accepted compiler output");
    assert_eq!(meowpuut_script::mbc::encode(verified.module()), bytes);
    bytes
}

fn draw_opcodes_in(code: &[u32]) -> BTreeSet<u8> {
    let mut out = BTreeSet::new();
    let mut pc = 0usize;
    while pc < code.len() {
        let w = Word(code[pc]);
        let op = Op::from_byte(w.op()).expect("valid opcode");
        if op == Op::Draw {
            out.insert(w.b());
        }
        pc += 1 + usize::from(op.shape().has_ext());
    }
    out
}

#[test]
fn host_abi_table_matches_contract() {
    // Non-Draws HOST_FNS precede SNAPSHOTS in lexicographic display order.
    let pads = host_abi::entries_for_cap(Cap::Pads);
    let pad_names: Vec<String> = pads
        .iter()
        .map(|e| match e.target {
            HostTarget::Fn(h) => h.display(),
            HostTarget::Snap(s) => format!("{}.{}", s.ns.name(), s.name),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        pad_names,
        vec![
            "pad.at", "pad.center", "pad.col", "pad.cols", "pad.down", "pad.held", "pad.index",
            "pad.rect", "pad.row", "pad.anyDown", "pad.count", "pad.rows",
        ]
    );
    assert_eq!((pads[7].fn_id, pads[7].args, pads[7].rets), (7, 1, 4)); // pad.rect -> 4 slots
    assert_eq!((pads[1].fn_id, pads[1].args, pads[1].rets), (1, 1, 2)); // pad.center -> vec2

    let rand_abi = host_abi::entries_for_cap(Cap::Rand);
    assert_eq!(rand_abi.len(), 4);
    assert_eq!(rand_abi[0].fn_id, 0); // rand.chance
    assert_eq!(rand_abi[2].fn_id, 2); // rand.next (0 -> 1)
    assert_eq!((rand_abi[2].args, rand_abi[2].rets), (0, 1));

    let sfx_abi = host_abi::entries_for_cap(Cap::Sfx);
    assert_eq!(sfx_abi.len(), 4);
    assert_eq!((sfx_abi[0].fn_id, sfx_abi[0].args, sfx_abi[0].rets), (0, 5, 0)); // sfx.note
    assert_eq!((sfx_abi[1].fn_id, sfx_abi[1].args, sfx_abi[1].rets), (1, 2, 0)); // sfx.play
    assert_eq!((sfx_abi[2].fn_id, sfx_abi[2].args, sfx_abi[2].rets), (2, 3, 0)); // sfx.synth
    assert_eq!((sfx_abi[3].fn_id, sfx_abi[3].args, sfx_abi[3].rets), (3, 4, 0)); // sfx.synthSeed (LATE)

    // Kit tokens: 0..14 return 4 rgba channels; 14..20 return 1 scalar/handle.
    let kit_abi = host_abi::entries_for_cap(Cap::Kit);
    assert_eq!(kit_abi.len(), 20);
    for i in 0..14 {
        assert_eq!((kit_abi[i].fn_id, kit_abi[i].args, kit_abi[i].rets), (i as u16, 0, 4));
    }
    for i in 14..20 {
        assert_eq!((kit_abi[i].fn_id, kit_abi[i].args, kit_abi[i].rets), (i as u16, 0, 1));
    }

    // Draw cap: 0 = draw.textWidth(6->1), 1 = box.h, 2 = box.w, 100..120 = L.<phrase>.
    let tw = host_abi::resolve_host(Cap::Draw, 0).expect("draw.textWidth");
    assert_eq!((tw.args, tw.rets), (6, 1));
    let box_h = host_abi::resolve_host(Cap::Draw, 1).expect("box.h");
    let box_w = host_abi::resolve_host(Cap::Draw, 2).expect("box.w");
    assert_eq!((box_h.args, box_h.rets, box_w.args, box_w.rets), (0, 1, 0, 1));
    let ready = host_abi::lookup_phrase("ready").expect("L.ready");
    let cat = host_abi::lookup_phrase("cat").expect("L.cat");
    assert_eq!((ready.fn_id, ready.rets, cat.fn_id, cat.rets), (PHRASE_FN_BASE, 1, PHRASE_FN_BASE + 19, 1));
}

#[test]
fn canvas_lantern_flight_and_harp_compile_and_verify() {
    let lantern = r#"@meow 8.0 for keyboard.canvas

cart {
  needs: cats draw haptic kit pads rand save sfx time
  rate: 30
  pads: one
}

struct Gate { x: num, gapY: num, passed: bool, treat: bool }

let W = 320
let H = 160
let CAT_X = 84
let CAT_R = 9
let GRAVITY = 420
let PUFF = -150
let GATE_W = 22
let GAP = 64
let GROUND = 150
let SPEED0 = 96
let SPEED_MAX = 150
let SPACING = 150

sprite fish 7x5 [kit.accent, kit.deck] {
  .11..1.
  1111.11
  1211111
  1111.11
  .11..1.
}

save { best: num = 0 }

state {
  phase: "ready" | "flying" | "over" = "ready"
  y: num = 80
  vy: num = 0
  score: num = 0
  speed: num = 96
  spawnIn: num = 0
  overFor: num = 0
  newBest: bool = false
  gates: list<Gate, 4>
}

fn clampY(v: num) -> num {
  return clamp(v, CAT_R, GROUND - CAT_R)
}

fn reset() {
  state.phase = "ready"
  state.y = 80
  state.vy = 0
  state.score = 0
  state.speed = SPEED0
  state.spawnIn = 0
  state.overFor = 0
  state.newBest = false
  state.gates.clear()
}

fn crash() {
  state.phase = "over"
  state.overFor = 0
  if state.score > save.best {
    save.best = state.score
    state.newBest = true
  }
  sfx.play("thud")
  haptic.tap("heavy")
}

on start { reset() }

on press(p) {
  if state.phase == "over" {
    if state.overFor > 0.5 && p.index >= 0 { reset() }
    return
  }
  state.phase = "flying"
  state.vy = PUFF
  sfx.play("pop", {gain: 0.9})
  haptic.tap("light")
}

on tick {
  if state.phase == "over" {
    state.overFor += time.dt
    state.y = clampY(state.y + state.vy * time.dt)
    return
  }
  if state.phase == "ready" {
    state.y = device.reduceMotion ? 80 : 80 + 6 * sin(time.t * 2.4)
    return
  }
  state.vy += GRAVITY * time.dt
  state.y = clampY(state.y + state.vy * time.dt)
  state.speed = min(SPEED0 + state.score * 3, SPEED_MAX)
  state.spawnIn -= time.dt
  if state.spawnIn <= 0 {
    state.spawnIn = SPACING / state.speed
    state.gates.push({treat: rand.chance(0.3), x: W + 20, gapY: rand.range(46, 104), passed: false})
  }
  var bumped = false
  for g in state.gates {
    g.x -= state.speed * time.dt
    if g.treat && hitCircle(CAT_X, state.y, CAT_R, g.x + GATE_W / 2, g.gapY, 6) {
      g.treat = false
      state.score += 2
      sfx.play("chime")
    }
    if !g.passed && g.x + GATE_W < CAT_X - CAT_R {
      g.passed = true
      state.score += 1
      sfx.play("drip")
    }
    let gapTop = g.gapY - GAP / 2
    let gapBottom = g.gapY + GAP / 2
    if hitBox(CAT_X - CAT_R, state.y - CAT_R, CAT_R * 2, CAT_R * 2, g.x, 0, GATE_W, gapTop) ||
       hitBox(CAT_X - CAT_R, state.y - CAT_R, CAT_R * 2, CAT_R * 2, g.x, gapBottom, GATE_W, GROUND - gapBottom) {
      bumped = true
    }
    if g.x < -30 { state.gates.remove(g) }
  }
  if bumped || state.y >= GROUND - CAT_R { crash() }
}

view {
  draw.clear(kit.deck)
  draw.rect(0, GROUND, W, H - GROUND, kit.deck2)
  for g in state.gates {
    let gapTop = g.gapY - GAP / 2
    let gapBottom = g.gapY + GAP / 2
    draw.rrect(g.x, -8, GATE_W, gapTop + 8, 8, kit.accent2)
    draw.circle(g.x + GATE_W / 2, gapTop - 10, 7, kit.accent)
    draw.rrect(g.x, gapBottom, GATE_W, GROUND - gapBottom + 8, 8, kit.pill)
    if g.treat {
      draw.sprite(fish, g.x + GATE_W / 2, g.gapY, {scale: 2})
    }
  }
  let catY = clampY(state.y)
  draw.cat("mimimo", state.phase == "over" ? "tumble" : (state.vy < 0 ? "puff" : "glide"), CAT_X, catY, 24)
  draw.number(state.score, W / 2, 20, {size: 18, color: kit.ink, align: "center"})
  draw.cat("momo", state.newBest ? "cheer" : "sit", 22, GROUND - 9, 18)
  if state.phase == "ready" {
    draw.text(L.tapToStart, W / 2, 124, {size: 11, color: kit.inkSoft, align: "center"})
  }
  if state.phase == "over" {
    draw.rrect(W / 2 - 62, 44, 124, 62, kit.radius, alpha(kit.bar, 0.92))
    draw.text(L.best, W / 2 - 6, 66, {size: 11, color: kit.inkSoft, align: "right"})
    draw.number(save.best, W / 2 + 2, 66, {size: 13, color: kit.ink, align: "left"})
    if state.newBest { draw.icon("star", W / 2 + 44, 62, 10, kit.accent) }
    draw.text(L.tapToRetry, W / 2, 92, {size: 11, color: kit.inkSoft, align: "center"})
  }
  for i in 0..10 {
    let sx = device.reduceMotion ? hash(i) * W : wrap(hash(i) * W - time.t * 6, 0, W)
    draw.circle(sx, 10 + hash(i + 40) * 60, 1.2, alpha(kit.inkSoft, 0.5))
  }
  a11y(L.score, {value: state.score})
}
"#;

    let canvas_caps = HostId::KeyboardCanvas.profile().caps;
    let bytes1 = compile_checked_source(lantern, HostId::KeyboardCanvas, canvas_caps);
    let bytes2 = compile_checked_source(lantern, HostId::KeyboardCanvas, canvas_caps);
    assert_eq!(bytes1, bytes2, "compilation must be byte-deterministic");

    let m = decode(&bytes1).expect("decode MBC1");
    assert_eq!(m.state_slots, 25); // 8 scalars + (1 + 4 * 4) list<Gate, 4>
    assert_eq!(m.save_slots, 1);
    assert_eq!(m.entries.len(), 4); // Start, Press, Tick, View
    assert!(m.entries.iter().any(|e| e.kind == EntryKind::Start));
    assert!(m.entries.iter().any(|e| e.kind == EntryKind::Press));
    assert!(m.entries.iter().any(|e| e.kind == EntryKind::Tick));
    assert!(m.entries.iter().any(|e| e.kind == EntryKind::View));

    // Momo's pentatonic harp: touch + release + pad queries + removeAt + sfx.note + circle outline.
    let harp = r#"@meow 8.0 for keyboard.canvas

cart {
  rate: 30
  pads: keys
}

struct Ripple { x: num, y: num, age: num, tone: num }

let LIFE = 0.8
let GROW = 40

state {
  ripples: list<Ripple, 16>
  lastPad: [num; 4]
  beat: num = 0
  played: num = 0
}

fn strike(i: num) {
  let degree = pad.col(i)
  sfx.note(degree, {scale: "pentatonic", voice: "kalimba", octave: 1 - pad.row(i), gain: 0.8})
  haptic.tap("light")
  if len(state.ripples) >= 16 { state.ripples.removeAt(0) }
  let c = pad.center(i)
  state.ripples.push({x: c.x, y: c.y, age: 0, tone: degree})
  state.beat = 1
  state.played += 1
}

on start {
  for k in 0..4 { state.lastPad[k] = -1 }
}

on press(p) {
  strike(p.index)
  state.lastPad[p.id] = p.index
}

on release(p) {
  state.lastPad[p.id] = -1
}

on touch(t) {
  if t.phase != "move" { return }
  let i = pad.at(t.x, t.y)
  if i >= 0 && i != state.lastPad[t.id] {
    strike(i)
    state.lastPad[t.id] = i
  }
}

on pause { state.beat = 0 }
on resume { state.beat = 0.2 }

on tick {
  for r in state.ripples {
    r.age += time.dt
    if r.age > LIFE { state.ripples.remove(r) }
  }
  if pad.anyDown || touch.count > 0 {
    let r0 = pad.rect(0)
    let tp = touch.pos(0)
    if pad.down(0) && touch.down(0) && pad.held(0) > 0 && r0.w > 0 && tp.x >= 0 {
      state.beat = min(state.beat + 0.1, 1)
    }
  }
  state.beat = max(state.beat - 2.5 * time.dt, 0)
}

view {
  for r in state.ripples {
    let k = r.age / LIFE
    let ring = mix(kit.accent, kit.accent2, r.tone / 9)
    let radius = device.reduceMotion ? 14 : 6 + GROW * r.age
    draw.circle(r.x, r.y, radius, alpha(ring, 1 - k), {outline: 2})
    draw.circle(r.x, r.y, 3 + 10 * k, alpha(ring, 0.5 * (1 - k)))
  }
  draw.cat("momo", "sit", 24, 132 - 4 * state.beat, 30)
  draw.icon("note", 290, 122, 10, kit.inkSoft)
  draw.number(state.played, 290, 142, {size: 12, color: kit.inkSoft, align: "center"})
  a11y(L.playAnyKey)
}
"#;
    let harp_bytes = compile_checked_source(harp, HostId::KeyboardCanvas, canvas_caps);
    let hm = decode(&harp_bytes).expect("decode harp");
    assert_eq!(hm.state_slots, 71);
    assert_eq!(hm.entries.len(), 8); // Start, Press, Release, Touch, Pause, Resume, Tick, View
}

#[test]
fn all_draw_shapes_transforms_shade_and_stdlib_lower_cleanly() {
    let canvas_all_ops = r#"@meow 8.0 for keyboard.canvas

cart {
  pads: keys
}

params {
  hue: num = 0.2 in 0..1 step 0.1
}

sprite gem 3x3 [kit.accent] {
  .1.
  111
  .1.
}

fn glow(uv: vec2, time: num, accent: vec3, dark: num) -> color {
  let d = distance(uv, vec2(0.5))
  let k = smoothstep(0.5, 0.0, d) * (0.5 + 0.5 * sin(time + dark))
  return rgba(accent.x * k, accent.y * k, accent.z * k, 0.8)
}

state {
  pts: [vec2; 4]
  ang: num = 15deg
}

on tick {
  if time.every(1) {
    let n = rand.int(0, 3)
    state.pts[n] = vec2(rand.next() * 40, clock.minute + date.day)
  }
}

view {
  let bg = scheme(hsl(hue, 0.4, 0.9), shade(#182030, -0.2))
  let fg = contrast(kit.ink, bg) < 4.5 ? ensureContrast(kit.ink, bg, 4.5) : rgb(0.9, 0.9, 0.95)
  draw.clear(bg)
  draw.shade(0, 0, box.w, box.h, glow)
  draw.rect(4, 4, 40, 20, fg, {outline: 1.5, to: kit.accent, angle: 45deg})
  draw.rrect(50, 4, 40, 20, 6, fg, {to: kit.pill})
  draw.circle(110, 14, 10, fg, {outline: 2})
  draw.ellipse(145, 14, 14, 8, fg)
  draw.line(4, 32, 80, 36, fg, {width: 2})
  draw.tri(90, 28, 106, 44, 84, 44, fg)
  let polyPts = [vec2(120, 30), vec2(140, 30), vec2(145, 44), vec2(118, 44)]
  draw.poly(polyPts, fg)
  draw.arc(170, 36, 10, 0, 180deg, fg, {width: 1.5})
  draw.sprite(gem, 200, 36, {scale: 2, rot: state.ang, flipX: true})
  draw.cat("mimimo", "loaf", 230, 36, 20, {rot: 0.1, flipX: false})
  draw.icon("paw", 260, 36, 12, fg)

  let v3 = cross(vec3(1, 0, 0), vec3(0, 1, 0))
  let u2 = normalize(vec2(3, 4))
  let eVal = ease("bounce", remap(noise(0.5) + noise2(u2), 0, 2, 0, 1)) + lerpAngle(0, 1, 0.5) + v3.z
  let label = fmt("{:03}/{:.1}", eVal, state.pts[0].x)
  let w = draw.textWidth(label, 12)
  let baseOpt = w > 20 ? "middle" : "top"

  draw.push()
  draw.translate(10, 60)
  draw.rotate(0.05)
  draw.scale(1, 1)
  draw.alpha(0.9)
  draw.clip(0, 0, 280, 80)
  draw.text(label, 8, 16, {size: 12, color: fg, align: "left", baseline: baseOpt, weight: "bold"})
  draw.number(pad.count + pad.rows, 120, 16)
  draw.pop()

  a11y(L.ready, {value: 1})
}
"#;

    let parsed = parse(canvas_all_ops);
    assert!(!parsed.report.has_errors(), "{:?}", parsed.report.diagnostics);
    let file = parsed.file.as_ref().unwrap();
    let mut sink = Sink::new();
    let Some(checked) = check::analyze(file, canvas_all_ops, HostId::KeyboardCanvas, &mut sink) else {
        panic!("check failed: {:?}", sink.finish().0);
    };
    let _ = meowpuut_script::bound::analyze(&checked, &mut sink);
    assert!(!sink.has_errors());

    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let overrides = ParamOverrides { values: vec![("hue".into(), ParamValue::Num(0.6))] };
    let bytes = compile_with_params(&checked, &policy, &overrides).expect("compile_with_params");
    verify(&bytes, &policy).expect("verify all canvas draw ops");
    let m = decode(&bytes).unwrap();
    let ops = draw_opcodes_in(&m.code);
    for want in [0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x10, 0x11, 0x12, 0x13, 0x14, 0x30] {
        assert!(ops.contains(&want), "missing DRAW opcode 0x{want:02X} in {ops:?}");
    }

    // BakeViews host (`deco.island`) exercises LIVE_CLOCK (0x20), LIVE_TIMER (0x21),
    // LIVE_PROGRESS (0x22), free text literals (`Cap::Text`), and all 5 named views.
    let island = r#"@meow 8.0 for deco.island

cart {
  session: focus
  states: work rest
  steps: 4
}

view compactLeading {
  draw.icon("paw", box.w / 2, box.h / 2, 12, kit.accent)
}

view compactTrailing {
  draw.timer(4, box.h / 2, {until: session.endsAt, size: 11, color: kit.ink, baseline: "middle"})
}

view minimal {
  draw.cat("momo", session.state == "work" ? "sit" : "sleep", box.w / 2, box.h / 2, 14)
}

view expanded {
  draw.clock(8, 16, {size: 12, color: kit.ink, format: "hm"})
  draw.progress(8, 28, box.w - 16, 6, kit.accent, {from: session.startedAt, until: session.endsAt})
  draw.text("專注", 8, 46, {size: 12, color: kit.inkSoft})
}

view lock {
  draw.number(session.step + session.steps + clock.at(9, 30) * 0 + battery.level * 100, 8, 18, {color: kit.ink})
}
"#;
    let island_bytes = compile_checked_source(island, HostId::DecoIsland, HostId::DecoIsland.profile().caps);
    let im = decode(&island_bytes).unwrap();
    assert_eq!(im.entries.len(), 5);
    let view_ids: Vec<u8> = im.entries.iter().map(|e| e.view).collect();
    assert_eq!(view_ids, vec![0, 1, 2, 3, 4]);
    let iops = draw_opcodes_in(&im.code);
    for want in [0x20, 0x21, 0x22] {
        assert!(iops.contains(&want), "missing LIVE_* opcode 0x{want:02X}");
    }
}

#[test]
fn policy_boundaries_and_host_const_folding() {
    // State initialisers without explicit `on start` emit a synthetic Start entry,
    // and `pad.count` / `pad.rows` fold to immediates without emitting `Op::Host`.
    let src = r#"@meow 8.0 for keyboard.canvas

cart {
  pads: keys
}

state {
  totalPads: num = pad.count + pad.rows
}

view {
  draw.number(state.totalPads, 16, 16, {color: kit.ink})
}
"#;
    let parsed = parse(src);
    let file = parsed.file.as_ref().unwrap();
    let mut sink = Sink::new();
    let checked = check::analyze(file, src, HostId::KeyboardCanvas, &mut sink).unwrap();
    let policy = Policy { host: HostId::KeyboardCanvas, granted: HostId::KeyboardCanvas.profile().caps };
    let bytes = compile(&checked, &policy).unwrap();
    let m = decode(&bytes).unwrap();
    assert!(m.entries.iter().any(|e| e.kind == EntryKind::Start), "synthetic Start entry required");

    // Confirm no `Op::Host` with `Cap::Pads` was emitted for folded `pad.count` / `pad.rows`.
    let mut pc = 0usize;
    while pc < m.code.len() {
        let w = Word(m.code[pc]);
        let op = Op::from_byte(w.op()).unwrap();
        if op == Op::Host {
            assert_ne!(w.b(), Cap::Pads as u8, "pad.count/pad.rows should fold to LoadI");
        }
        pc += 1 + usize::from(op.shape().has_ext());
    }

    // Wrong policy host fails fast.
    let wrong_host = Policy { host: HostId::DecoPet, granted: HostId::DecoPet.profile().caps };
    assert!(matches!(compile(&checked, &wrong_host), Err(CompileError::HostMismatch { .. })));

    // Missing capability in policy fails fast.
    let missing_draw = Policy {
        host: HostId::KeyboardCanvas,
        granted: HostId::KeyboardCanvas.profile().caps.minus(CapSet::of(&[Cap::Draw])),
    };
    assert_eq!(compile(&checked, &missing_draw), Err(CompileError::CapNotGranted { cap: Cap::Draw }));

    // BakeTheme host (`keyboard.theme`) rejects VM bytecode compilation.
    let theme_src = "@meow 8.0 for keyboard.theme\npalette light {\n  ink: #112233\n}\n";
    let t_parsed = parse(theme_src);
    let mut t_sink = Sink::new();
    let t_checked = check::analyze(t_parsed.file.as_ref().unwrap(), theme_src, HostId::KeyboardTheme, &mut t_sink).unwrap();
    let t_policy = Policy { host: HostId::KeyboardTheme, granted: HostId::KeyboardTheme.profile().caps };
    assert_eq!(compile(&t_checked, &t_policy), Err(CompileError::UnsupportedExec { host: HostId::KeyboardTheme }));
}
