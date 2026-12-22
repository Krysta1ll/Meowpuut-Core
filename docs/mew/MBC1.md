# MBC1 — Mew bytecode, v8.0, cost table 1

Contract between the compiler (writer) and the VM (reader). Code:
`crates/meowpuut-script/src/mbc/` (`format.rs` = this table, `verify.rs` = the rules).
Spec: LANGUAGE.md §16.2–16.3. Register VM, untagged 8-byte cells, 32-bit instructions.

## Byte layout (little-endian)

| off | size | field |
|---|---|---|
| 0 | 4 | magic `"MBC1"` |
| 4 | 1+1 | lang major, minor = 8, 0 |
| 6 | 2 | cost table = 1 |
| 8 | 2 | host = index in `HostId::ALL` (keyboard.canvas = 1); must equal the verifying host |
| 10 | 4 | caps, bit `1 << Cap as u32` — informational, never trusted |
| 14 | 2×8 | counts: consts, types (=0), funcs, entries, state_slots, save_slots, max_stack, max_depth |
| 30 | 2×5 | section byte lengths: consts, funcs, entries, code, block_fuel |
| 40 | … | sections in that order, no padding; 40 + Σlengths = file length (or followed by the optional non-empty `ext_table`) |

- **consts**: records `u8 tag` + body. tag 0 = `f64` (finite). tag 1 = `u16 len` + UTF-8. Exactly `consts` records.
- **funcs** (12 B): `u32 start, u32 len` (code words), `u16 regs, u8 params, u8 rets`. Functions tile the code
  section in order (f0 starts at 0, each starts where the previous ends, last ends at code end), `len ≥ 1`.
- **entries** (4 B): `u8 kind, u8 view, u16 func`. kinds: 0 start, 1 tick, 2 pause, 3 resume, 4 press, 5 release,
  6 touch, 7 view. `view` = index in the host's view list for kind 7 (0 = unnamed view), else 0. Unique per kind
  (per view index for views). Entry fn has `rets = 0` and `params` = 7 for press/release (Pad: index row col id x y
  held), 4 for touch (id phase x y), else 0. press/release need cap `pads`, touch needs `touch`.
- **code**: `u32` words. **block_fuel** (8 B): `u32 start` (absolute word), `u32 fuel`; strictly ascending.

## Instruction encoding

`op = w & 0xFF, a = w>>8 & 0xFF, b = w>>16 & 0xFF, c = w>>24, bx = w>>16 (u16)`. Unused fields must be 0.
Jump targets `bx` are **relative to the function start**. `GETGX SETGX GETSVX SETSVX GETRX SETRX HOST` take one
extension word `lo | hi << 16`. Registers `r[0..regs)`; params arrive in `r[0..params)`; other registers start at 0.

## Opcodes (stack effect = registers read → written; fuel = cost table 1)

| op | name | operands | effect | fuel |
|---|---|---|---|---|
| 00 | NOP | — | — | 1 |
| 01 | MOV | a b | r[a] ← r[b] | 1 |
| 02 | LOADK | a bx | r[a] ← const bx (must be Num) | 1 |
| 03 | LOADS | a bx | r[a] ← bx as handle (const bx must be Str) | 1 |
| 04 | LOADI | a bx | r[a] ← (bx as i16) as f64 — bools 0/1, enum ordinals | 1 |
| 10–14 | ADD SUB MUL DIV MOD | a b c | r[a] ← r[b] ∘ r[c], saturate ±1e15 (§6.5) | 1 |
| 15 | NEG | a b | r[a] ← −r[b] | 1 |
| 16 17 | MIN MAX | a b c | | 1 |
| 18 19 | POW ATAN2 | a b c | r[a] ← f(r[b], r[c]) | 2 |
| 1A | MATH | a b c | r[a] ← fn[c](r[b]); c: 0 abs 1 floor 2 ceil 3 round 4 sqrt 5 sin 6 cos 7 tan 8 exp 9 ln 10 sign 11 fract 12 asin 13 acos 14 atan | 2 |
| 20–23 | EQ NE LT LE | a b c | r[a] ← 0/1 | 1 |
| 24 | NOT | a b | r[a] ← r[b]==0 | 1 |
| 25 26 | AND OR | a b c | 0/1 | 1 |
| 30 | JMP | bx | pc ← bx, **forward only** | 1 |
| 31 32 | JT JF | a bx | if r[a]≠0 (JT) / =0 (JF): pc ← bx, forward only | 1 |
| 33 | LOOP | a bx | r[a] −= 1; if r[a] ≥ 1: pc ← bx, **backward only** (target ≤ pc) | 1 |
| 34 | JMP_BACK | bx | pc ← bx, **backward only**; the `while` back edge, bounded only by fuel (rule 7) | 2 |
| 38 | CALL | a b | r[a..a+rets) ← fn b(r[a..a+params)); needs a+max(params,rets) ≤ regs | 4 |
| 39 | RET | a b | return r[a..a+b); b must equal the fn's rets | 1 |
| 40 41 | GETG SETG | a bx | r[a] ↔ state[bx]; SETG writes state | 1 |
| 42 43 | GETGX SETGX | a b +ext(base,len) | r[a] ↔ state[base + idx(r[b])], len ≥ 1, base+len ≤ state_slots | 2 |
| 44 45 | GETSV SETSV | a bx | r[a] ↔ save[bx]; needs cap `save`; SETSV writes | 1 |
| 48 49 | GETSVX SETSVX | a b +ext(base,len) | G-14: r[a] ↔ save[base + idx(r[b])], len ≥ 1, base+len ≤ save_slots; needs cap `save`; SETSVX writes | 2 |
| 46 47 | GETRX SETRX | a b +ext(base,len) | r[a] ↔ r[base + idx(r[b])], base+len ≤ regs | 2 |
| 50 | HOST | a b c +ext(fn,rets) | r[a..a+rets) ← host fn `fn` of cap b (`Cap as u8`) on r[a..a+c) | 4 |
| 60 | DRAW | a b c | emit MDL1 op b from r[a..a+arity); c = MDL1 flags (POLY: point count 3–16; PATH_EX: sub-op; TEXT_BOX: span count ≤ 8) | 4 |
| 61 | DRAWPX | a b c +ext(list,cap) | G-07: emit MDL1 `PARTICLES` (b = 0x4F, c = 0) from pool `state[list]` with r[a..a+11) | 8 + 2/live particle |
| 62 | PEMIT | a +ext(list,cap) | G-13: `particles.emit` into pool `state[list]` from r[a..a+11) | 8 + 12/added particle |
| 63 | PSTEP | a +ext(list,cap) | G-13: `particles.step` on pool `state[list]` with r[a..a+3) | 8 + 10/live particle |
| 70 | TIMER | a b c | timer op b on slot c (< 8): 0 after, 1 every (r[a] secs, r[a+1] tag Str), 2 cancel, 3 clear (c = 0), 4 active, 5 remaining (→ r[a]); needs cap `time` | 2 |

`idx(x)`: the VM truncates and must bounds-check against `len` at run time (verifier proves only the span).
Handles (Str cells) are const indices; the VM checks a handle is a Str const where it consumes one.

**DRAW arity** (colour = 4 regs r g b a in 0–1; text = 5 regs: template Str handle + 4 args):
CLEAR 01:4 · RECT 02:8 · RRECT 03:9 · CIRCLE 04:7 · ELLIPSE 05:8 · LINE 06:9 · TRI 07:10 · POLY 08:2n+4 · ARC 09:10 ·
TEXT 0A:14 (x y size colour align weight text) · SPRITE 0B:6 · CAT 0C:7 · ICON 0D:9 · SHADE 0E:5 · PUSH 10:0 · POP 11:0 ·
XFORM 12:6 · ALPHA 13:1 · CLIP 14:4 · LIVE_CLOCK 20:10 · LIVE_TIMER 21:10 · LIVE_PROGRESS 22:10 · A11Y 30:7.
Operand order = the MDL1 field order of LANGUAGE.md §16.4. MDL1 v2 ops the VM emits (wave 2; the builder bumps the
list header to version 2 on the first one): BLEND_MODE 47:1 (mode 0–15, c = 0) · PATH_EX 4B with c = sub-op: begin
solid 00:11, begin gradient 02:16, move 10:2, line 11:2, quad 12:4, cubic 13:6, close 14:0, end 1F:0 · TEXT_BOX
4C:20 + 8·spans (c = spans ≤ 8) · IMAGE 4D:13 (slot fit sampling x y w h u0 v0 u1 v1 alpha radius; the builder
writes IMAGE_DEF 4E once per slot itself). Any other op in 0x40–0x54 is E-MBC-027 (`PARTICLES` 4F only via `DRAWPX`;
`ANIM_ENTRY` 54, the keyboard builder's press-balloon rise, is host-list only).
**CLIP pixel rule** (C§8.5): a pixel is inside iff its centre is inside the rect under the transform current at
the `CLIP`, half-open (centre on the left/top edge in, right/bottom out); no margin, no outward rounding. Axis-aligned
(`b = c = 0` or `a = d = 0`) = the scissor `[ceil(x0 − 0.5), ceil(x1 − 0.5)) × [ceil(y0 − 0.5), ceil(y1 − 0.5))` over the
transformed corners' min/max; rotated/skewed = the rotated rect itself, not its bounding box.

## Blocks and fuel

A block starts at every function start, every jump/LOOP target and the instruction after JMP/JT/JF/LOOP/RET;
each must have a block_fuel record, and records may only sit on instruction boundaries. A block runs to the next
block start or function end. `fuel` must **equal** the sum of its instructions' fuel. The VM charges `fuel` on
entering a block (so every LOOP back-edge is a fuel check) and returns `OutOfFuel` before running it.
The last instruction of a function is JMP or RET.

## Verifier rules (all linear) and codes

| code | rule |
|---|---|
| E-MBC-001 | file > 64 KiB |
| 002 | shorter than header / lengths don't add up |
| 003 | magic · 004 lang ≠ 8.0 or cost ≠ 1 · 005 host ≠ verifying host |
| 006 | section length vs count/record size; consts section > 8 KiB |
| 007 | counts: types ≠ 0, funcs > 96, entries > 32, state > 1024, save > 256 cells (G-14); max_depth / max_stack ≠ computed or over 16 / 2048 |
| 008 | const record malformed · 009 function table · 010 entry table |
| 011 | unknown opcode or MATH fn · 012 extension word past fn end · 013 register span · 014 const index/kind |
| 015 | state/save slot span · 016 CALL fn index · 017 jump target (outside fn, not a block-start boundary, wrong direction) |
| 018 | block table (not ascending, off-boundary, missing leader) · 019 block fuel ≠ computed |
| 020 | call cycle · 021 falls off end · 022 RET count · 023 reserved field ≠ 0 |
| 024 | cap not granted by the host policy (HOST cap, DRAW → `draw`, GETSV/SETSV/GETSVX/SETSVX → `save`, TIMER → `time`) |
| 025 | view-reachable code writes state (SETG/SETGX/SETSV/SETSVX, TIMER writes) or calls an acting cap (`rand sfx haptic`) |
| 026 | DRAW reachable from a non-view entry · 027 bad DRAW op / POLY count |
| 028 | malformed `ext_table` / save record / out-of-range `fx_table` constant / bad `fx_table` reference (LANGUAGE.md §16.3 rule 8) |
| 029 | a block ending in a back edge (`LOOP`/`JMP_BACK`) charges < 2 fuel (rule 7; was 028 on g11 before the G-14 merge) |

`max_depth` = frames on the deepest chain from any entry (entry counts 1); `max_stack` = Σ regs on the heaviest
chain. The VM sizes its register stack from `max_stack` after verification.

## Limits

64 KiB file, 8 KiB consts, 96 funcs (64 + 32 entries), 256 regs/fn, 2048 stack slots, depth 16, 1024 state,
256 save cells in ≤ 32 fields, POLY ≤ 16 points, 8 timers, 4 image slots, 64 `fx_table` records, TEXT_BOX ≤ 8 spans,
paths ≤ 1024 verbs / 3072 points. Fuel budgets per entry are host data (CANVAS §13.1: start 100 000, tick 40 000,
event 8 000, view 40 000), not in the file.

## Open for the next tasks

- Vectors, colours, records and arrays are scalarised into consecutive registers/state slots (`Type::slots`).

## `HOST` (`0x50`) Function ID Table & `DRAW` (`0x60`) Details

Shared contract in `crates/meowpuut-script/src/mbc/host_abi.rs` (compiler ↔ VM):

- Every `Act::Draws` function in `HOST_FNS` emits `DRAW` (`0x60`), never `HOST` (`0x50`). `draw.number(n, x, y, opts)` lowers to `DRAW 0x0A` (`TEXT`) with template `"{}"` and `arg0 = n`. `draw.translate`/`rotate`/`scale` lower to `DRAW 0x12` (`XFORM` `a, b, c, d, tx, ty` where `x' = a*x + c*y + tx, y' = b*x + d*y + ty`).
- On `DRAW` `0x02` (`RECT`), `0x03` (`RRECT`), `0x04` (`CIRCLE`), `0x05` (`ELLIPSE`), `0x07` (`TRI`): `c` carries `MDL1` fill flags (`bit 0`: `+1` reg `outline_width` after `color`; `bit 1`: `+5` regs `to_r, to_g, to_b, to_a, angle_rad` after `color`/`outline_width`; `0x03` also allows `bit 2 = squircle`). On `0x0A` (`TEXT`), `0x20` (`LIVE_CLOCK`), `0x21` (`LIVE_TIMER`), `c` bits `0..1` carry `baseline` (`0 = alphabetic`, `1 = middle`, `2 = top`). See `host_abi::draw_total_arity(op, c)`.
- Closed enum ordinals (`LOADI` / host args & rets / `Touch.phase`) use the 0-based index in the canonical signature slice of `check::sig::enums` (`HOST_ENUM_TABLES` lookup order: `CAT`, `POSE`, `ICON`, `SOUND`, `HAPTIC`, `ALIGN`, `BASELINE`, `WEIGHT`, `CLOCK_FORMAT`, `NOTE_SCALE`, `NOTE_VOICE`, `EASE`, `APPEARANCE`, `LOCALE`, `SESSION_KIND`, `TOUCH_PHASE`, `PATH_FILL`, `PATH_CAP`, `PATH_JOIN`, `TEXT_BOX_ALIGN`, `VALIGN`, `OVERFLOW`, `TOUCH_SWIPE`, then `host::kit::KIT_FONTS`, `BLEND_MODE`) (or `cart.states` declaration order for `session.state`).
- For each capability `cap: Cap` (`b = cap as u8`), `ext.lo` (`fn_id: u16`) and `(c = args, ext.hi = rets)` are:
  1. Non-`Draws` `HOST_FNS` with `h.ns.cap() == cap`, sorted lexicographically by `h.display()` (`0..K`). Optional record fields (`Arg::Opts`) are flattened after positional arguments in `enums.rs` field order with defaults filled by the compiler.
  2. `SNAPSHOTS` with `s.ns.cap() == cap`, sorted lexicographically by `"{ns}.{name}"` (`K..K+S`; `SnapTy::Const` keeps its slot even when folded to `LOADK`/`LOADI`).
  3. Special tables: `Cap::Kit` (`b = 8`) uses `index in KIT_TOKENS` (`0..14` colour tokens: `0 -> 4` rgba; `14..20` `radius, stroke, material, motif, font, dark`: `0 -> 1`); `Cap::Draw` (`b = 6`) `L.<phrase>` uses `100 + index in PHRASES` (`100..120`, `0 -> 1` `Str` handle).

| `b` (`Cap`) | `fn_id` | symbol | `args -> rets` | notes |
|---|---|---|---|---|
| `0` (`Asset`) | `0..=2` | `asset.height`, `asset.image`, `asset.width` | `1 -> 1` | G-09: image slot handle; `asset.image` only as a top-level `let` initialiser |
| `1` (`Battery`) | `0`, `1` | `battery.charging`, `battery.level` | `0 -> 1` | bool `0/1`; `0..=1` |
| `3` (`Clock`) | `0` | `clock.at` | `2 -> 1` | `(hour, minute) -> ts` |
| `3` (`Clock`) | `1..=3` | `clock.dayFrac`, `clock.hour`, `clock.minute` | `0 -> 1` | |
| `4` (`Date`) | `0..=4` | `date.day`, `date.dayOfYear`, `date.month`, `date.weekday`, `date.year` | `0 -> 1` | |
| `5` (`Device`) | `0..=3` | `device.locale`, `device.lowPower`, `device.reduceMotion`, `device.scheme` | `0 -> 1` | `LOCALE` (`0=zh, 1=en, 2=ja`); bools; `APPEARANCE` (`0=light, 1=dark`) |
| `6` (`Draw`) | `0` | `draw.textWidth` | `6 -> 1` | `(text[5], size) -> width` |
| `6` (`Draw`) | `1`, `2` | `box.h`, `box.w` | `0 -> 1` | view logical size |
| `6` (`Draw`) | `3` | `draw.textMetrics` | `9 -> 3` | G-10 (`DRAW_TEXT_METRICS_FN_ID`): `(text[5], w, size, lineHeight, weight) -> vec3`; options flattened in `TEXT_METRICS_OPTS` order |
| `6` (`Draw`) | `100..=119` | `L.ready` … `L.cat` | `0 -> 1` | `100 + index in PHRASES` → `Str` handle |
| `7` (`Haptic`) | `0` | `haptic.pattern` | `1 -> 0` | G-15: `fx_index` (`0..64`, preceded by `LOADI`); `haptic[]` encodes `0x80 \| fx_index` |
| `7` (`Haptic`) | `1` | `haptic.tap` | `1 -> 0` | `HAPTIC` (`0=light, 1=medium, 2=heavy`) |
| `8` (`Kit`) | `0..=13` | `kit.deck` … `kit.border` | `0 -> 4` | `KIT_TOKENS[0..14]` → `r, g, b, a` |
| `8` (`Kit`) | `14..=19` | `kit.radius`, `stroke`, `material`, `motif`, `font`, `dark` | `0 -> 1` | `KIT_TOKENS[14..20]` (`num`/`Str`/`KIT_FONTS`/bool) |
| `9` (`Motion`) | `0..=2` | `motion.available`(0→1), `gravity`(0→3), `tilt`(0→2) | see symbol | G-18: 1/16 g quantised, ≤ 10 Hz, latched per tick |
| `10` (`Pads`) | `0..=8` | `pad.at`(2→1), `center`(1→2), `col`(1→1), `cols`(1→1), `down`(1→1), `held`(1→1), `index`(2→1), `rect`(1→4), `row`(1→1) | see symbol | `rect` returns `x, y, w, h` |
| `10` (`Pads`) | `9..=11` | `pad.anyDown`, `pad.count`, `pad.rows` | `0 -> 1` | `10, 11` folded consts (indices reserved) |
| `12` (`Rand`) | `0..=3` | `rand.chance`(1→1), `int`(2→1), `next`(0→1), `range`(2→1) | see symbol | deterministic PCG32 |
| `14` (`Session`) | `0..=6` | `session.endsAt`, `kind`, `minutes`, `startedAt`, `state`, `step`, `steps` | `0 -> 1` | `6` folded const (index reserved) |
| `15` (`Sfx`) | `0` | `sfx.note` | `5 -> 0` | `(degree, scale, voice, octave, gain)` |
| `15` (`Sfx`) | `1` | `sfx.play` | `2 -> 0` | `(name, gain)` |
| `15` (`Sfx`) | `2` | `sfx.synth` | `3 -> 0` | `(fx_index, pitch, gain)`; `sfx[]` is `u32`, kind 2 |
| `17` (`Time`) | `0` | `time.every` | `1 -> 1` | `(seconds) -> bool` |
| `17` (`Time`) | `1..=4` | `time.dt`, `time.rate`, `time.t`, `time.tick` | `0 -> 1` | |
| `18` (`Touch`) | `0` | `touch.delta` | `1 -> 2` | G-17: `(id) -> (dx, dy)` |
| `18` (`Touch`) | `1`, `2` | `touch.down`(1→1), `touch.pos`(1→2) | see symbol | |
| `18` (`Touch`) | `3..=6` | `touch.count`, `touch.pinch`, `touch.rotate`, `touch.swipe` | `0 -> 1` | G-17: `swipe` is a `TOUCH_SWIPE` ordinal |

`Cats` (2), `Particles` (11), `Save` (13) and `Text` (16) have no `HOST` entries (`DRAW CAT`, `DRAWPX`/`PEMIT`/`PSTEP`,
`GETSV*`/`SETSV*`, folded text). `timer.*` lowers to `TIMER` (`0x70`), `path.*`/`draw.path` to `DRAW PATH_EX`.
Table generated from `host_abi::entries_for_cap` over `Cap::ALL`.

## `ext_table` (optional trailing section, `mbc/ext.rs`)

Omitted when empty (`timers == 0 && assets.is_empty() && fx_table.is_empty() && sprites.is_empty() && save_fields == 0 && save_schema_hash == [0; 32]`). When present at byte offset `40 + Σlengths`:

- Header (8 B): `u8 timers (<=8)`, `u8 assets (<=4)`, `u16 fx_count (<=64)`, `u16 save_fields (<=32)`, `u8 sprites (<=16)`, `u8 pad (=0)` (byte 6 was a zero pad, so a module written before the sprite table reads as 0 sprites and still loads).
- `asset_ids[assets]` (36 B each): `u8 kind (0 img | 1 builtin)`, `u8[32] hash`, `u8[3] pad (=0)`.
- `fx_table[fx_count]` tagged records (`u8 tag`):
  - `tag = 0`: G-16 `SynthPatch` — `u8 wave (0..=4)`, `u16 pad (=0)`, `f64[11]` (`freq to attack decay sustain hold release gain cutoff vibrato_depth vibrato_rate`, ranges per CANVAS.md §9.2).
  - `tag = 2`: G-7 `SynthPatch2` — `u8 wave (0..=4)`, `u8 filter (0 low | 1 band | 2 high)`, `u8 pad (=0)`, `f64[16]` (the tag 0 eleven, then `q noise noise_center noise_q noise_decay`; ranges per CANVAS.md §9.2). Written only for a patch that uses a G-7 field, so every older patch stays tag 0, byte for byte; a tag 2 record that uses none is rejected. `sfx.synthSeed` points at tag 0 or 2.
  - `tag = 1`: G-15 `HapticPattern` — `u8 seg_count (1..=16)`, `u16 pad (=0)`, `segs[seg_count]` (20 B each: `f32 at` in `0..=2` non-decreasing, `u8 kind` `0 tap | 1 buzz`, `u8[3] pad (=0)`, `f32 strength` in `0..=1`, `f32 sharp` in `0..=1`, `f32 dur`: `0` for `tap`, `0.01..=0.5` for `buzz`, and `at + dur <= 2.0`).
- `sprites[sprites]` (program pixel art, `L§9.4`/`C§8.3`; compiler order = `sprite` declaration order = the index `SPRITE`/sprite particles name): `u8 w (1..=16)`, `u8 h (1..=16)`, `u8 colors (1..=7)`, `u8 pad (=0)`, `u8 palette[colors]` (`KIT_TOKENS` index of a colour token, `< 14`), `u8 pixels[ceil(w*h/2)]` — 4-bit cells row-major, high nibble first, `0` transparent, `v` = `palette[v-1]` (`v <= colors`), spare low nibble of an odd count `= 0`.
- `save_schema_hash` (32 B): all zeros when `save_fields == 0`.
- Verifier rule 8 (`E-MBC-028`): every `ext_table` count/pad/value is checked on decode; every `HOST (Cap::Haptic, fn_id=0)` (`haptic.pattern`, `1 -> 0`) and `HOST (Cap::Sfx, fn_id=2)` (`sfx.synth`, `3 -> 0`) must be immediately preceded in the same basic block by `LOADI a, fx_index` (`a` = its first argument register) naming a `tag 1` / `tag 0` record respectively. `encode_ext` writes haptic records first, then synth records (compile order).

## G-14 save record in `ext_table` (`mbc/save_msb1.rs`)

Present iff the module declares `save` (`save_slots` now ≤ 256 flattened cells; `save_slots > 0` without it → E-MBC-028).
After `save_schema_hash`: `u8[32] cart_hash` · `f64[save_slots] defaults` · per cell a domain: `u8 tag` 0 num · 1 bool ·
2 color · 3 enum range (`u8 min, u8 max`) · 4 enum set (`u8 n` 1..32, `u8[n]` strictly increasing). Wave 2: one
`ExtTable { timers, assets, fx_table }` + `Module::save_meta`; `encode_ext` / `decode_ext` own the header and call
`save_msb1::{encode,decode}_save_record` after the hash. A non-zero schema hash without a save record, or a present but
empty `ext_table`, is E-MBC-028. E-MBC-024/025 cover GETSVX/SETSVX like GETSV/SETSV.

## G-07 particles

- `61 DRAWPX a b c +ext(list, cap)`, fuel 8 + 2 per live particle (charged at run time): `b = 0x4F`, `c = 0`; `r[a..a+11)` = shape (0 circle, 1 square, 2 sprite), ref, colour(4), end colour(4), blend (< 0 = scope mode); `state[list]` = length, then `cap` × 7 `Particle` cells.
- Verifier: caps `draw` + `particles` (E-MBC-024), `1 ≤ cap ≤ host particle cap` and `list + 1 + 7·cap ≤ state_slots` (015), view-only (026). `state_slots` ≤ 1024, or ≤ 1024 + 3586 when `particles` is granted (007).
- `Cap::Particles` = bit/`b` 11 (between `Pads` and `Rand`); `Rand`…`Touch` moved up by one (table above regenerated).

## G-13 VM particles

- `62 PEMIT a +ext(list, cap)`: `r[a..a+11)` = n, x, y, speed lo/hi, angle lo/hi, life lo/hi, size lo/hi; fuel 8 + 12 per particle actually added (charged at run time, before the write).
- `63 PSTEP a +ext(list, cap)`: `r[a..a+3)` = gravity x, y, drag; fuel 8 + 10 per live particle. `b = c = 0` on both.
- Verifier: cap `particles` (E-MBC-024), never view-reachable (025); across `DRAWPX`/`PEMIT`/`PSTEP` at most 2 distinct pools, disjoint, inside `state`, capacity ≥ 1, total ≤ host particle cap (015).
- `particles.emit`/`step` are `Act::Pool` and have no `HOST` entry; `Ns::Particles` maps to `Cap::Particles`.

## Capability bits, builder and C ABI

- `caps` header and host masks: bit `i` = `Cap::ALL[i]` (19 caps after G-07: `Asset` = bit 0 … `Particles` = 11 …
  `Touch` = bit 18). The insertion of `Asset` (0), `Motion` (9) and `Particles` (11) shifted every later bit: a host that
  grants "everything" must pass all 19 bits (e.g. `u32::MAX`; `caps_from_mask` ignores bits ≥ 19). A stale `0xFFFF`
  drops `Text`, `Time` and `Touch`.
- `check::sig::host::VM_DRAW` (what `mpl_prompt` offers live hosts) now also lists `blend`, `path`, `image`, `textBox`.
- `Mdl1Builder` keeps one `version` field (max over emitted ops); `drawlist::validate_with_max_version` is the only validator.
- C ABI (`include/meowpuut.h`): `MPLVmCart { u32 struct_size, u8 pad_layout, u8 rate, u8 pads_outline, u8 reserved }`;
  `MPLVmEnv` appends `MPLVmTouchGestures gestures` (88 B) then `i8 gravity_q[3]` (1/16 g, −16..=16), `u8 motion_on`, `u8 motion_reserved[4]`;
  `MPLVmStepOut.sfx` is `uint32_t[8]`; new `mpl_vm_skip_ticks`, `mpl_fx_pcm`.

## Host ABI (mobile)

- Caps clamp: `mbc::Policy::effective()` = `granted ∩ host.profile().caps`, applied on entry to `mbc::verify` and
  `mbc::compile_with_params` (every C/JNI/wasm path). Hosts pass `UINT32_MAX`; raw MBC1 calling `session` under
  `keyboard.canvas` → `MPL_VM_E_VERIFY`. `CapSet::intersect`.
- Threading: functions taking `MPLVm*` run on the VM's stepping thread; `mpl_vm_synth_pcm`, `mpl_vm_pad_at` are thread-free.
- fx by handle: `MPLVmSynthPatch` (96 B), `mpl_vm_fx_synth`, `mpl_vm_synth_pcm` (bytes = `mpl_fx_pcm`), `MPLVmHapticSeg` (20 B),
  `mpl_vm_fx_haptic`, `MPL_VM_HAPTIC_MAX_SEGS 16`. G-7 adds (old calls unchanged, `MPL_VM_E_ARG` for a tag 2 record): `MPLVmSynthPatch2` (136 B, starts with `struct_size`),
  `mpl_vm_fx_synth2`, `mpl_vm_synth_pcm2(patch2, semitone, seed, ...)`, `mpl_fx_pcm2`; JNI `mplVmFxSynth2(JI)[D` (18 doubles) and `mplVmSynthPcm2([DII)[S`. G-8: `MPLVmLimits` gains a tail `uint32_t features`
  (both 32 and 36 byte structs accepted; bit 0 = `MPL_VM_FEATURE_HAPTIC_LEVEL`). New HOST fns `haptic.level` and `sfx.synthSeed` are in `host_abi::LATE` (ids after the shipped ones). `mpl_fx_pcm` is app-only (`script`). JNI `mplVmFxSynth(JI)[D`
  `mpl_vm_shader(vm, idx, target, &len)` gives the text of a bundled cart's shader for `draw.shade` / `draw.shadeShape` (target 0 MSL, 1 AGSL, 2 GLSL ES 3.00); the lists carry only its id, so a host compiles each text once. JNI `mplVmShader`; `mplVmLoadUpdate` loads a save written by another version of the same cart.
  (12 doubles: wave + 11 values), `mplVmSynthPcm([DI)[S`, `mplVmFxHaptic(JI)[F` (5 floats/segment: at, dur, strength, sharp, kind).
- `MPLVmCart.needs`: `MPL_CART_NEEDS_MOTION 1`, `MPL_CART_HAS_SAVE 2`; source JSON `"needsMotion"`, `"hasSave"`.
- Router: `mpl_vm_router_{create,destroy,down,move,up,cancel,cancel_all,drain}` (drain cap ≥ `MPL_VM_ROUTER_MAX_EVENTS 8`),
  `mpl_vm_pad_at`; JNI `mplVmRouter*`, `mplVmPadAt`; `mplVmRouterDrain(J[I)I` packs `[kind, pad, touch, phase, x, y]` per event.
- JNI `mplVmSetMotion(JIIIZ)I`; `mplVmLoadSave` reads up to 2056 B; `mplVmRenderView(JI[B[I)I` (`lenOut[0]` on OK / E_BUFFER).
- `mkd_text_advances` + JNI `mkdTextAdvances([BFI)[F`; header `MPL_VM_MSB1_MAX_BYTES 2152u`, `MKD_MDL_VERSION_MAX 3u`.
- `MSV1` slot count is now `u16` at bytes 5..7 (byte 7 pad); blobs of ≤ 255 cells are unchanged, 256 cells (2056 B) round-trip.
- ABI lock: `crates/meowpuut-ffi/tests/vm_abi.{c,rs}` (C sizes/offsets = Rust `size_of`/`offset_of`).
- Program sprites: the compiler writes the `ext_table` sprite table above; the verifier
  (decode, `E-MBC-028`) checks count `<= 16` (`limits::SPRITES`), `w, h` in `1..=16`, `1..=7` colours, palette `< 14`, every cell
  `<= colors`, zero pads. `int32_t mpl_vm_sprite(const MPLVm*, uint32_t idx, uint8_t *rgba_out, size_t cap, uint16_t *w, uint16_t *h)`
  → straight-alpha sRGB RGBA8 resolved with the VM's current `kit_rgba`; `*w`/`*h` also on `MPL_VM_E_BUFFER` (need `w*h*4`,
  `MPL_VM_SPRITE_MAX_BYTES 1024` always fits), `MPL_VM_E_ARG` past the table. VM thread only. Hosts upload each sprite once per kit
  (nearest) and re-upload after `mpl_vm_set_env` changes the kit; hosts never parse `ext_table`. JNI `mplVmSprite(JI[I)[B`
  (`whOut[0..2]` = w, h; null past the table). Rust: `SpriteDef::write_rgba(&env.kit_colors, out)` (the function the FFI wraps;
  the reference raster takes `Rasterizer::set_program_sprites`). Keyboard-theme sprites keep their existing path.
- Mixer (item 12, P2.1): `MPLVmMixer *mpl_vm_mixer_create(void)`, `mpl_vm_mixer_destroy`, `int32_t mpl_vm_mixer_render(MPLVmMixer*,
  const MPLVmMixVoice *starts, size_t n_starts, float volume, int16_t *out, size_t frames, uint64_t *ended_ids, size_t ended_cap,
  size_t *n_ended)`; `MPLVmMixVoice { uint64_t id; const int16_t *pcm; size_t len; float gain; }` (32 B on 64-bit),
  `MPL_VM_MIXER_VOICES 8`. 48 kHz mono s16; starts begin at the buffer start in order, a 9th sounding voice steals the oldest,
  an empty start ends at once; `ended_ids` = stolen/empty starts then voices finished in this buffer; `ended_cap ≥ n_starts + 8`
  (else `MPL_VM_E_BUFFER`, `*n_ended` = need). Limiter: voices sum with −12 dBFS headroom, instant-attack / 50 ms-release peak
  limiter ≤ −12 dBFS, × volume, truncated (`|s| ≤ 8230 × volume`). Owned by the audio render thread; no allocation, lock or
  syscall in render; PCM stays alive until its id is reported ended. Rust: `mbc::FxMixer<S: AsRef<[i16]>>` (`start`, `mix`) — the
  one mixer the FFI wraps. JNI `mplVmMixerCreate()J`, `mplVmMixerDestroy(J)V`, `mplVmMixerRender(J[J[Ljava/nio/ByteBuffer;[FIF
  Ljava/nio/ByteBuffer;I[J)I` (direct native-order buffers, returns n_ended or a negative rc). Vector `vectors/g16_mixer.json`.
