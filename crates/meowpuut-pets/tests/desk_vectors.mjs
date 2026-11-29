// Golden vectors for the desk-pet core (crates/meowpuut-pets/src/desk.rs), recorded from the reference
// implementation design-preview/pc/pets/pets-core.js.
//
//   node crates/meowpuut-pets/tests/desk_vectors.mjs [path/to/pets-core.js]
//
// Writes Tests/pets-desk.json, replayed by crates/meowpuut-pets/tests/golden_desk.rs.
//
// Stage 1 (record) runs the prototype on fixed scenes. The harness differs from the prototype's own page in ways
// that do not change its logic, each needed for a bit-exact replay:
//   H1  pace = 1 (the demo pace never reaches the native core; r2 §8.5).
//   H2  Math.hypot is replaced by sqrt(a*a + b*b), which the Rust port uses (Math.hypot's rounding is
//       implementation-defined; r2 §8.5).
//   H3  After each update the harness repeats update(t) until nothing changes (at most 8 times), restoring the
//       held cat's swing damping each time. This is what the Rust update does instead of the prototype's
//       "come back in 1 ms" (FINAL §4.6 item 3, pets-core.js L662): every plan step that can run now runs now.
//   H4  The IME is the FINAL one (§4.6 item 2): the prototype receives the quantized composition origin as its
//       caret rectangle and the fixed-size keep-out box as its candidate rectangle, so both sides see the same
//       inputs. Scenes are written with integer coordinates and frame-aligned (16 ms) times.
// Stage 2 (adjust) applies FINAL §4 where it deliberately changed the behaviour; every adjusted case lists its
// edits under "adjustments" and keeps "source": "adjusted".
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, "../../..");

function findCore() {
  if (process.argv[2]) return resolve(process.argv[2]);
  let d = REPO;
  for (let i = 0; i < 6; i++) {
    const p = join(d, "design-preview/pc/pets/pets-core.js");
    if (existsSync(p)) return p;
    d = dirname(d);
  }
  throw new Error("pets-core.js not found; pass its path");
}
const CORE_PATH = findCore();
const CORE_SRC = readFileSync(CORE_PATH, "utf8");

function loadCore() {
  const ctx = vm.createContext({});
  vm.runInContext("Math.hypot = (a, b) => Math.sqrt(a * a + b * b);", ctx); // H2
  vm.runInContext(CORE_SRC, ctx, { filename: "pets-core.js" });
  return vm.runInContext("PetsCore", ctx);
}

// ------------------------------------------------------------------------------------------------ worlds
// The Mac desktop of the prototype (1440 x 900, menu bar 24, clay cats at size m: BAND 58), measured with fixed
// numbers instead of the DOM: browser (700,96 640x500), app (1004,562 336x232, sill at +166), memo (130,258
// 600x392), Dock 452..988 (top 832), the cat door in the menu bar at x 1180.
const OWNER = { browser: 1, app: 2, memo: 3 };
function macWorld({ memoDx = 0, memo = true, shelf = true } = {}) {
  const g = [
    { id: 1, kind: "edge", owner: 1, x0: 784, x1: 1328, y: 96, ox: 700, behind: true, peekOnly: false },
    { id: 2, kind: "edge", owner: 2, x0: 1088, x1: 1328, y: 562, ox: 1004, behind: true, peekOnly: false },
    { id: 3, kind: "home", owner: 2, x0: 1034, x1: 1310, y: 728, ox: 1004, behind: false, peekOnly: false },
  ];
  if (memo) g.push({ id: 4, kind: "edge", owner: 3, x0: 214 + memoDx, x1: 718 + memoDx, y: 258, ox: 130 + memoDx, behind: true, peekOnly: false });
  if (shelf) {
    g.push({ id: 5, kind: "shelf", owner: 0, x0: 466, x1: 974, y: 832, ox: 0, behind: true, peekOnly: false });
    g.push({ id: 6, kind: "floor", owner: 0, x0: 14, x1: 444, y: 900, ox: 0, behind: false, peekOnly: false });
    g.push({ id: 7, kind: "floor", owner: 0, x0: 996, x1: 1426, y: 900, ox: 0, behind: false, peekOnly: false });
  } else {
    g.push({ id: 8, kind: "floor", owner: 0, x0: 14, x1: 1426, y: 900, ox: 0, behind: false, peekOnly: false });
  }
  return { grounds: g, sides: [], doors: { out_x: 1180, out_y: 84, out_vy: 0, home_x: 1180 }, walls: { x0: 0, x1: 1440, top: 24, bottom: 940 } };
}
// A small desk for the keep-out case: window 1's edge under window 2's caret line.
function yieldWorld() {
  return {
    grounds: [
      { id: 1, kind: "edge", owner: 1, x0: 200, x1: 800, y: 400, ox: 150, behind: true, peekOnly: false },
      { id: 2, kind: "edge", owner: 2, x0: 900, x1: 1300, y: 200, ox: 850, behind: true, peekOnly: false },
      { id: 3, kind: "shelf", owner: 0, x0: 100, x1: 1300, y: 860, ox: 0, behind: true, peekOnly: false },
    ],
    sides: [], doors: { out_x: 700, out_y: 84, out_vy: 0, home_x: 700 }, walls: { x0: 0, x1: 1440, top: 24, bottom: 940 },
  };
}
// The prototype's own shape for a world.
function jsWorld(w, core) {
  return {
    grounds: w.grounds.map(g => ({ ...g, owner: g.owner || null })),
    sides: w.sides.map(s => ({ dir: s.dir, gid: s.ground, standX: s.stand_x })),
    doors: { out: { x: w.doors.out_x, y: w.doors.out_y, vy: w.doors.out_vy }, home: { x: w.doors.home_x } },
    walls: { ...w.walls },
    keepOut: core ? core.S.world.keepOut : [],
    caretWin: core ? core.S.world.caretWin : null,
  };
}

// ------------------------------------------------------------------------------------------------ settings
const CLAY_M = { mimi: { w: 34, h: 52 }, momo: { w: 35, h: 52 } };
// The prototype's clay: no loaf, groom, back; "walk" is the stand-in (pets-art.js clayCan).
const ART_PROTO_CLAY = ["sleep", "walk", "peek", "side"];
// FINAL §4.4: the clay cats as they ship (no walk frames: they hop).
const ART_SHIP_CLAY = ["sleep", "peek", "side"];
const DAY = 20416, MINUTE = 942, SEED = 20261123;

// ------------------------------------------------------------------------------------------------ the IME (H4)
const Q = 8;
function pulseRects(p) {
  if (!p.has) return { caret: null, cand: null };
  const x = p.ox * Q, y = p.oy * Q, lh = p.line * Q;
  const caret = { x, y, w: Q, h: lh };
  let cand = null;
  if (p.composing) {
    const h = p.expanded ? 280 : 80;
    cand = { x: x - 22, y: (p.above ? y - 6 - h : y + lh + 6) - Q, w: 440 + Q, h: h + 2 * Q };
  }
  return { caret, cand };
}
const frame = t => Math.ceil(t / 16) * 16;

// ------------------------------------------------------------------------------------------------ scenes
// Each step: { t (frame-aligned ms), do, ... }. Cats: "mimi" | "momo".
function lifeScene() {
  return {
    name: "life", about: "Both cats come out of the menu-bar door, the first lands and greets, then they live on their own; you stop at 0.2 s and both doze off (Mimimo at 120 s, Momo 20 s later).",
    world: [macWorld()], art: [ART_PROTO_CLAY, ART_PROTO_CLAY], until: 150000,
    steps: [
      { t: 208, do: "pointer", x: 720, y: 450, down: 0 },
      { t: 304, do: "out", cat: "mimi", on: 1 },
      { t: 912, do: "out", cat: "momo", on: 1 },
    ],
  };
}
// Ten minutes of own life with you present (a small pointer move every 90 s keeps you "here" without pointing
// near them), from both doors, on a desk with window sides; varies the seed, the hour and the art.
function longLifeScene(name, seed, minute, art, size, about) {
  const w = macWorld();
  w.sides = [{ dir: -1, ground: 5, stand_x: 520 }, { dir: 1, ground: 5, stand_x: 900 }];
  const steps = [{ t: 0, do: "pointer", x: 60, y: 400, down: 0 }, { t: 304, do: "out", cat: "mimi", on: 1 }, { t: 608, do: "out", cat: "momo", on: 1 }];
  for (let k = 1; k <= 6; k++) steps.push({ t: k * 90000, do: "pointer", x: 60 + k, y: 400, down: 0 });
  return { name, about, seed, minute, size, world: [w], art: [art, art], until: 600000, steps };
}
function typingScene() {
  const steps = [
    { t: 0, do: "pointer", x: 600, y: 500, down: 0 },
    { t: 0, do: "place", cat: "mimi", ground: 4, x: 334 }, { t: 0, do: "stay", cat: "mimi" },
    { t: 0, do: "place", cat: "momo", ground: 1, x: 934 }, { t: 0, do: "stay", cat: "momo" },
  ];
  // The memo's typing line: starts at x 160 ("- " is 12 pt), top 318, 22 pt tall; a committed grapheme is 16 pt.
  const words = { jintian: 2, xiawu: 2, qu: 1, haibian: 2, chi: 1 };
  let width = 12, seq = 0, keys = 0, commits = 0, graphemes = 0, comp = "", t = 800, k = 0, last = 0;
  const origin = () => ({ has: 1, ox: Math.floor((160 + width) / Q), oy: Math.floor(318 / Q), line: Math.ceil(22 / Q) });
  const push = composing => {
    const at = Math.max(frame(t), last + 16); last = at;
    steps.push({ t: at, do: "pulse", seq: ++seq, keys, commits, graphemes, composing, ...origin(), expanded: 0, above: 0, owner: OWNER.memo });
  };
  for (const ch of "jintian xiawu qu haibian chi sush") {
    if (ch === " ") { keys++; commits++; graphemes += words[comp]; width += 16 * words[comp]; comp = ""; push(0); t += 300; }
    else { keys++; comp += ch; push(1); t += 100 + ((k++ * 37) % 60); }
  }
  return {
    name: "typing", about: "Mimimo walks along the memo's top edge with your typing, one key one step, trotting above 7 keys a second, a happy hop on each commit; the caret column moves only on commits (quantized origin). Momo sits on the browser's edge. Ends 4.5 s after the last key, still composing.",
    world: [macWorld()], art: [ART_PROTO_CLAY, ART_PROTO_CLAY], until: last + 4512, lastKey: last, steps,
  };
}
function dragScene() {
  const steps = [
    { t: 0, do: "pointer", x: 600, y: 500, down: 0 },
    { t: 0, do: "place", cat: "momo", ground: 4, x: 514 }, { t: 0, do: "stay", cat: "momo" },
    { t: 0, do: "place", cat: "mimi", ground: 5, x: 560 }, { t: 0, do: "stay", cat: "mimi" },
    { t: 608, do: "press", cat: "momo", x: 514, y: 216 },
  ];
  for (let i = 1; i <= 24; i++) {
    const q = i / 24, x = Math.round(514 - q * 150 - q * q * q * 300), y = Math.round(216 - q * 120 - Math.sin(q * Math.PI) * 30), t = 608 + i * 32;
    steps.push({ t, do: "drag", cat: "momo", x, y }, { t, do: "pointer", x, y, down: 1 });
  }
  steps.push({ t: 608 + 25 * 32, do: "release", cat: "momo" });
  return {
    name: "drag", about: "Momo is lifted off the memo's edge by the scruff, swung up and left, and thrown: she bounces off the screen's left side and lands hard on the floor (a drop).",
    world: [macWorld()], art: [ART_PROTO_CLAY, ART_PROTO_CLAY], until: 4000, steps,
  };
}
function sleepScene() {
  return {
    name: "sleep", about: "Nobody touches anything after 0 s: Mimimo dozes off at 120 s on the browser's edge, Momo 20 s later on the sill.",
    world: [macWorld()], art: [ART_PROTO_CLAY, ART_PROTO_CLAY], until: 150000,
    steps: [
      { t: 0, do: "pointer", x: 600, y: 500, down: 0 },
      { t: 0, do: "place", cat: "mimi", ground: 1, x: 984 }, { t: 0, do: "stay", cat: "mimi" },
      { t: 0, do: "place", cat: "momo", ground: 3, x: 1124 }, { t: 0, do: "stay", cat: "momo" },
    ],
  };
}
function duetScene(name, art, about) {
  return {
    name, about, world: [macWorld()], art: [art, art], until: 5008,
    steps: [
      { t: 0, do: "pointer", x: 200, y: 300, down: 0 },
      { t: 0, do: "place", cat: "mimi", ground: 5, x: 646 }, { t: 0, do: "stay", cat: "mimi" },
      { t: 0, do: "place", cat: "momo", ground: 5, x: 826 }, { t: 0, do: "stay", cat: "momo" },
      { t: 512, do: "force", cat: "mimi", act: "boop" },
    ],
  };
}
function yieldScene() {
  return {
    name: "yield", about: "Composition starts in window 2 while Mimimo sits on window 1's edge inside the caret line's keep-out: she trots out along the edge to the near side, then sits.",
    world: [yieldWorld()], art: [ART_PROTO_CLAY, ART_PROTO_CLAY], until: 3008,
    steps: [
      { t: 0, do: "pointer", x: 600, y: 600, down: 0 },
      { t: 0, do: "place", cat: "mimi", ground: 1, x: 500 }, { t: 0, do: "stay", cat: "mimi" },
      { t: 304, do: "pulse", seq: 1, keys: 0, commits: 0, graphemes: 0, composing: 1, has: 1, ox: 50, oy: 48, line: 2, expanded: 0, above: 0, owner: 2 },
      { t: 2512, do: "pulse", seq: 2, keys: 0, commits: 0, graphemes: 0, composing: 0, has: 1, ox: 50, oy: 48, line: 2, expanded: 0, above: 0, owner: 2 },
    ],
  };
}
function rideScene() {
  const world = [macWorld()], steps = [
    { t: 0, do: "pointer", x: 600, y: 500, down: 0 },
    { t: 0, do: "place", cat: "momo", ground: 4, x: 400 }, { t: 0, do: "stay", cat: "momo" },
    { t: 0, do: "place", cat: "mimi", ground: 5, x: 600 }, { t: 0, do: "stay", cat: "mimi" },
  ];
  for (let k = 1; k <= 30; k++) { world.push(macWorld({ memoDx: 6 * k })); steps.push({ t: 496 + 16 * k, do: "world", i: world.length - 1 }); }
  world.push(macWorld({ memoDx: 220 })); steps.push({ t: 1008, do: "world", i: world.length - 1 });
  world.push(macWorld({ memo: false })); steps.push({ t: 1504, do: "world", i: world.length - 1 });
  return {
    name: "ride", about: "You drag the memo right with Momo on it: she rides along, loses her grip on a 2,500 pt/s jerk (and, as in the prototype, lands right back on the same edge), then falls to the Dock when the memo closes.",
    world, art: [ART_PROTO_CLAY, ART_PROTO_CLAY], until: 4000, steps,
  };
}
function gameScene() {
  return {
    name: "game", about: "A full-screen game hides the cats; meanwhile the Dock goes away; when the game ends they fall to the new floor.",
    world: [macWorld(), macWorld({ shelf: false })], art: [ART_PROTO_CLAY, ART_PROTO_CLAY], until: 2512,
    steps: [
      { t: 0, do: "pointer", x: 600, y: 500, down: 0 },
      { t: 0, do: "place", cat: "mimi", ground: 5, x: 600 }, { t: 0, do: "stay", cat: "mimi" },
      { t: 0, do: "place", cat: "momo", ground: 5, x: 800 }, { t: 0, do: "stay", cat: "momo" },
      { t: 304, do: "hidden", on: 1 },
      { t: 608, do: "world", i: 1 },
      { t: 912, do: "hidden", on: 0 },
    ],
  };
}

// ------------------------------------------------------------------------------------------------ stage 1: record
const CATS = ["mimi", "momo"];
const r100 = v => Math.floor(v * 100 + 0.5);
// pets-view.js logical() with drawClay's seat overrides: what the shell draws.
function drawn(c, now) {
  if (c.body === "away" || c.body === "glass") return "none";
  if (c.seat === "behind") return ["peek", "rest", "lounge"].includes(c.pose) ? c.pose : (c.behindPose || "peek");
  if (c.seat === "side") return "side";
  if (c.react) return c.react.pose;
  if (c.body === "held") return "held";
  if (c.body === "air") return c.pose === "jump" ? "jump" : "air";
  if (c.prepUntil) return "prep";
  if (now - c.landAt < 110) return "land";
  return c.pose;
}
function tuple(core, id) {
  const c = core.S.cats[id], now = core.S.now;
  return [c.body === "away" ? "home" : c.body, r100(c.x), r100(c.y), c.facing < 0 ? -1 : 1, drawn(c, now),
    (c.react && c.react.face) || c.face, c.seat, c.act, c.react ? c.react.kind : "", c.asleep ? 1 : 0, r100(c.sink)];
}
function settle(core, t) { // H3
  for (let k = 0; k < 8; k++) {
    const before = JSON.stringify(core.S.cats);
    const held = CATS.map(id => core.S.cats[id].held && { ang: core.S.cats[id].held.ang, angV: core.S.cats[id].held.angV });
    core.update(t);
    CATS.forEach((id, i) => { if (held[i] && core.S.cats[id].held) Object.assign(core.S.cats[id].held, held[i]); });
    if (JSON.stringify(core.S.cats) === before) break;
  }
}

function record(PetsCore, scene, hook) {
  const art = { mimi: scene.art[0], momo: scene.art[1] };
  const size = scene.size ? { mimi: { w: scene.size[0][0], h: scene.size[0][1] }, momo: { w: scene.size[1][0], h: scene.size[1][1] } } : CLAY_M;
  const core = PetsCore.create({ seed: scene.seed ?? SEED, minute: scene.minute ?? MINUTE, pace: 1, reduceMotion: false, mode: "full", size,
    can: (cat, need) => art[cat].includes(need) || need === "walk" });
  core.setWorld(jsWorld(scene.world[0], null));
  const frames = [], events = [];
  let si = 0;
  for (let t = 0; t <= scene.until; t += 16) {
    core.update(t); settle(core, t);
    while (si < scene.steps.length && scene.steps[si].t <= t) {
      const s = scene.steps[si++];
      if (s.t !== t) throw new Error(`${scene.name}: step at ${s.t} is not on a frame`);
      apply(core, scene, s);
      if (hook) hook(core, s);
    }
    frames.push({ t, cats: CATS.map(id => tuple(core, id)) });
    for (const e of core.drain()) {
      if (e.type === "graphemes") continue;
      events.push([t, e.type, e.cat || ""]);
    }
  }
  return { frames, events };
}
function apply(core, scene, s) {
  switch (s.do) {
    case "world": core.setWorld(jsWorld(scene.world[s.i], core)); break;
    case "place": core.place(s.cat, s.ground, s.x); break;
    case "stay": core.plan(s.cat, [{ k: "sit", ms: 1e9 }], "sit"); break;
    case "out": core.setOut(s.cat, !!s.on); break;
    case "pointer": core.pointer(s.x, s.y, !!s.down); break;
    case "press": core.press(s.cat, s.x, s.y); break;
    case "drag": core.drag(s.cat, s.x, s.y); break;
    case "release": core.release(s.cat); break;
    case "force": core.force(s.cat, s.act); break;
    case "hidden": core.setHidden(!!s.on, "game"); break;
    case "pulse": {
      const { caret, cand } = pulseRects(s);
      const prev = scene._prev || { keys: 0, commits: 0, first: true };
      const dk = prev.first ? Math.min(s.keys, 1) : s.keys - prev.keys, dc = prev.first ? Math.min(s.commits, 1) : s.commits - prev.commits;
      scene._prev = { keys: s.keys, commits: s.commits };
      core.compose(!!s.composing, caret, cand, s.owner || null);
      if (dk > 0) core.key();
      if (dc > 0) core.commit(s.graphemes);
      break;
    }
    default: throw new Error("step " + s.do);
  }
}
function changes(frames) {
  const out = [], last = [null, null];
  for (const f of frames) f.cats.forEach((tu, i) => { const k = JSON.stringify(tu); if (k !== last[i]) { last[i] = k; out.push([f.t, i, ...tu]); } });
  return out;
}

// ------------------------------------------------------------------------------------------------ stage 2: adjust (FINAL §4)
// typing: 乙 and "never sit down in your way".
function adjustTyping(scene, rec) {
  const firstKey = scene.steps.find(s => s.do === "pulse" && s.keys > 0).t, last = scene.lastKey;
  for (const f of rec.frames) {
    if (f.t >= firstKey) {
      // FINAL §4.2 (乙): from the first key Momo sits on the candidate glass, drawn by the IME; her desk window
      // fades where she was. Her prototype frames (still on the browser's edge) are replaced.
      const m = f.cats[1];
      f.cats[1] = ["glass", m[1], m[2], m[3], "none", "neutral", "top", "glass", "", 0, 0];
    }
    const q = f.t - last;
    if (q >= 1200) {
      // FINAL §4.3: a pause on the edge of the window you type in is spent behind the edge (edge_rest, then
      // edge_lounge), not sitting on it (prototype: sit, then look).
      const k = f.cats[0];
      f.cats[0] = [k[0], k[1], k[2], k[3], q >= 4000 ? "lounge" : "rest", k[5], "behind", k[7], k[8], k[9], k[10]];
    }
  }
  return [
    { final: "§4.2", what: "Momo: body glass, pose none, act glass from the first key (t " + firstKey + ")", why: "Typing seat 乙: Momo stays on the candidate glass while you type; the prototype (丙) left her on the desk." },
    { final: "§4.3", what: "Mimimo: seat behind, pose rest from 1.2 s after the last key, lounge from 4 s", why: "May walk with you, never sit down in your way: on the edge of the window you type in she waits behind the edge (prototype: sit, then look)." },
  ];
}
// duet_hop: the clay cats ship without walk frames, so the boop's approach walks become hops. Expressed by
// handing the prototype the plan FINAL implies (each walk longer than half a body is a jump to the same spot on
// the same ground), so its own physics and plan engine produce the vector.
function hopRewrite(core, s) {
  if (s.do !== "force") return;
  for (const id of CATS) {
    const c = core.S.cats[id], half = CLAY_M[id].w / 2;
    c.plan = c.plan.map(st => st.k === "walk" && Math.abs(st.to - c.x) > half ? { k: "jump", gid: c.gid, x: st.to } : st);
  }
}

// ------------------------------------------------------------------------------------------------ main
const PetsCore = loadCore();
const cases = [];
function add(scene, opts = {}) {
  const rec = record(PetsCore, scene, opts.hook);
  const adjustments = opts.adjust ? opts.adjust(scene, rec) : opts.adjustments || [];
  const steps = scene.steps.map(({ ...s }) => s);
  cases.push({
    name: scene.name, about: scene.about, source: adjustments.length ? "adjusted" : "prototype", adjustments,
    settings: { seed: scene.seed ?? SEED, day: DAY, minute: scene.minute ?? MINUTE, mode: "full", reduce: 0, typing: "split", art: scene.art, size: scene.size ?? [[34, 52], [35, 52]] },
    until: scene.until, worlds: scene.world, steps, changes: changes(rec.frames), events: rec.events,
  });
}
add(lifeScene());
add(longLifeScene("life_dawn", 99, 400, ART_PROTO_CLAY, null, "Ten minutes at dawn (roaming ×1.5) with the clay cats and two window sides to hold; you are here but not pointing near them."));
add(longLifeScene("life_pixel", 7, 1100, ["loaf", "sleep", "back", "walk", "peek"], [[66, 48], [60, 45]], "Ten minutes in the evening with the pixel cats (loaf, back, ★peek; no groom, no side), 3 pt pixels."));
add(typingScene(), { adjust: adjustTyping });
add(dragScene());
add(sleepScene());
add(duetScene("duet", ART_PROTO_CLAY, "Mimimo proposes a boop on the Dock: both walk to the middle, face each other, wait 0.5 s and are happy for 1.2 s, then sit (walk frames: pixel cats, or clay once walk_1–4 arrive)."));
add(duetScene("duet_hop", ART_SHIP_CLAY, "The same boop with the clay cats as they ship (no walk frames): each hops to its place instead of walking."), {
  hook: hopRewrite,
  adjustments: [{ final: "§4.4", what: "The approach walks (71 pt each) are hops: crouch 120 ms, fly, land, then the rest of the plan", why: "Clay cats only hop until walk_1–4 exist; the stand-in walk (idle sway and bounce) does not ship. Recorded by giving the prototype the jump plan this implies." }],
});
add(yieldScene());
add(rideScene());
add(gameScene());

const out = {
  format: "meowpuut-pets-desk-1",
  about: [
    "Golden vectors for the desk-pet core (crates/meowpuut-pets/src/desk.rs), recorded from design-preview/pc/pets/pets-core.js by crates/meowpuut-pets/tests/desk_vectors.mjs.",
    "Replay: Desk::new(settings, seed); set_world(worlds[0]) at 0 ms; then for t = 0, 16, 32 ... until: update(t), then the steps with that t in order, then compare.",
    "clock = [mono_ms t, local day, local minute]. Positions are hundredths of a point, floor(v * 100 + 0.5).",
    "changes: [t, cat (0 Mimimo, 1 Momo), body, x, y, facing, pose (drawn), face, seat, act, react, asleep, sink]; a row is written when any field of that cat changed.",
    "events: [t, pet | play | drop | moment | step | home, mimi | momo | both | \"\"].",
    "pulse steps carry running counters and the quantized origin (8 pt quanta); owner is the window holding the origin.",
    "source: prototype = recorded as is; adjusted = FINAL.md §4 edits listed under adjustments.",
  ],
  reference: { file: "design-preview/pc/pets/pets-core.js", sha256: createHash("sha256").update(CORE_SRC).digest("hex") },
  harness: ["H1 pace 1", "H2 hypot = sqrt(a*a + b*b)", "H3 update repeated at the same t until nothing changes (no 1 ms wake)", "H4 FINAL pulse: quantized origin and fixed keep-out box as the prototype's rectangles"],
  cases,
};
const path = join(REPO, "Tests/pets-desk.json");
writeFileSync(path, JSON.stringify(out, null, 1).replace(/\[\n\s+([^[\]{}]*?)\n\s*\]/g, (m, inner) => "[" + inner.replace(/\n\s+/g, " ") + "]") + "\n");
console.log(`wrote ${path}: ${cases.length} cases, ${cases.reduce((n, c) => n + c.changes.length, 0)} changes, ${cases.reduce((n, c) => n + c.events.length, 0)} events`);
