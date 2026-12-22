//! The four examples of LANGUAGE.md §4.1–§4.4, verbatim, shared by the
//! stage tests (moved here from `s2_format.rs` by S3).
#![allow(dead_code)]

/// LANGUAGE.md §4.1, verbatim.
pub const EXAMPLE_A: &str = r##"@meow 8.0

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
  deck: #DCE8E6 -> #C8DAD7 @ 180deg
  bar: #E7F0EE ink #1F3332 / #556E6C
  pill: #3E6B68 -> #2E5250 text #F7FBFA
  keys: #EAF2F0 util #D4E2DF text #1C2F2E border #A9C1BE accent #3E6B68
}

layout { }
type { }
"##;

/// LANGUAGE.md §4.2, verbatim.
pub const EXAMPLE_B: &str = r##"@meow 8.0 for keyboard.theme

params {
  hue: num = 0.50 in 0..1
  peaks: num = 4 in 2..6 step 1
}

let paper = hsl(hue, 0.28, 0.92)
let ink = hsl(hue, 0.30, 0.15)
let tint = scheme(hsl(hue, 0.38, 0.32), hsl(hue, 0.36, 0.58))

palette light {
  deck: ${paper} -> ${shade(paper, -0.06)} @ 180deg
  bar: ${shade(paper, 0.03)} ink ${ink} / ${mix(ink, paper, 0.35)}
  pill: #3E6B68 -> #2E5250 text ${paper}
  keys: ${shade(paper, 0.04)} util ${shade(paper, -0.08)} text ${ink} border ${mix(ink, paper, 0.7)} accent #3E6B68
}

motifs {
  for i in 0..peaks {
    mountainRange at ${(i + 0.5) / peaks * 100}% 82% scale ${0.9 + 0.25 * (i % 2)}x rot 0deg ${tint} @ 24%
  }
  if peaks <= 4 {
    moonPhase at 84% 20% scale 0.75x rot -12deg #C9A96E / #DFC189 @ 32%
  }
}

fn mist(uv: vec2, time: num, accent: vec3) -> vec4 {
  var v = 0.0
  for i in 0..3 {
    let k = 1.7 + i * 1.3
    v += sin(uv.x * k + time * 0.3 + cos(uv.y * k * 0.8)) / k
  }
  return vec4(mix(accent, vec3(1.0), 0.2 + 0.2 * v), 0.4)
}

deckShader @ 38% { use mist }

layout { }
type { }
"##;

/// LANGUAGE.md §4.3, verbatim.
pub const EXAMPLE_C: &str = r##"@meow 8.0 for deco.widget

cart {
  needs: battery draw kit
  sizes: small
  refresh: 15min
}

kit {
  deck: #F6F1E7 / #1B1F24
  ink: #2B2A28 / #ECE7DC
  accent: #D98E5F / #F0A878
}

view small {
  draw.rrect(0, 0, box.w, box.h, kit.radius, kit.deck)
  for i in 0..5 {
    let lit = battery.level > i * 0.2 + 0.05
    draw.circle(18 + i * 11, 18, 3.5, lit ? kit.accent : alpha(kit.ink, 0.3))
  }
  draw.clock(14, box.h - 18, {size: 24, color: kit.ink})
  a11y(L.battery, {value: round(battery.level * 100)})
}
"##;

/// LANGUAGE.md §4.4, verbatim.
pub const EXAMPLE_D: &str = r##"@meow 8.0 for keyboard.canvas

cart {
  needs: cats draw kit pads rand save sfx time
  rate: 30
  pads: one
}

struct Lantern { x: num, gapY: num, passed: bool }

let W = 320
let H = 160
let CAT_X = 84
let GRAVITY = 420
let PUFF = -150

save { best: num = 0 }

state {
  phase: "ready" | "flying" | "over" = "ready"
  y: num = 80
  vy: num = 0
  score: num = 0
  lanterns: list<Lantern, 4>
}

fn reset() {
  state.phase = "ready"
  state.y = 80
  state.vy = 0
  state.score = 0
  state.lanterns.clear()
}

on start { reset() }

on press(p) {
  if state.phase == "over" { reset() } else {
    state.phase = "flying"
    state.vy = PUFF
    sfx.play("pop")
  }
}

on tick {
  if state.phase != "flying" { return }
  state.vy += GRAVITY * time.dt
  state.y += state.vy * time.dt
  if time.every(1.4) {
    state.lanterns.push({x: W + 20, gapY: rand.range(48, 112), passed: false})
  }
  for l in state.lanterns {
    l.x -= 96 * time.dt
    if !l.passed && l.x < CAT_X {
      l.passed = true
      state.score += 1
    }
    if l.x < -30 { state.lanterns.remove(l) }
  }
  if state.y < 8 || state.y > H - 8 {
    state.phase = "over"
    if state.score > save.best { save.best = state.score }
  }
}

view {
  draw.clear(kit.deck)
  for l in state.lanterns {
    draw.rrect(l.x, l.gapY - 60, 22, 30, 8, kit.accent)
  }
  draw.cat("mimimo", state.vy < 0 ? "puff" : "glide", CAT_X, state.y, 24)
  draw.number(state.score, W / 2, 20, {size: 18, color: kit.ink, align: "center"})
  a11y(L.score, {value: state.score})
}
"##;

pub const EXAMPLES: [&str; 4] = [EXAMPLE_A, EXAMPLE_B, EXAMPLE_C, EXAMPLE_D];
