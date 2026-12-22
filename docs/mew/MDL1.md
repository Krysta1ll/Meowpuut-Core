# MDL1 Draw List & Keyboard Replay Contract (v1.0; list versions 1–5)

> **Summary for the Core builder, the platform replayers (iOS, Android, web) and `deco.*` hosts**.
> Normative definitions live in the spec next to this file:
> - Binary wire format, geometry clamping, area accounting (`R-AREA`), and 7-rule validator: [LANGUAGE.md](LANGUAGE.md) §16.4
> - Host `draw.*` API, closed enums, and budgets: [HOSTS.md](HOSTS.md) §3.1–§3.3
> - `@meow 8.0 for keyboard.theme` pipeline, first-party built-in skins, shapes, shadows, glyph atlases, animation math, and damage regions: [HOSTS.md](HOSTS.md) §5.1–§5.10
> - Canvas blend/flicker constraints: [CANVAS.md](CANVAS.md) §8.6
> - C ABI (`mkd_*`): `crates/meowpuut-ffi/include/meowpuut.h` (`#ifdef MEOWPUUT_KDL`; the Mew v2 draft in `#ifdef MEOWPUUT_MEW_V2_DRAFT`)
> - Layout contract v2 (`MLI1`/`MLY1`/`MLC1`): [LAYOUT.md](LAYOUT.md); theme pack (`THM1`): [THM.md](THM.md)

---

## 1. Architecture & Host-Generic Replay

1. **One Format (`MDL1`)**: Both `keyboard.theme`, `keyboard.canvas`, and Nyadeco (`deco.widget`, `deco.island`, `deco.lock`, `deco.icon`, `deco.wallpaper`, `deco.charge`, `deco.pet`) emit and replay the same `MDL1` binary draw list. Keep Swift (Metal) and Kotlin (API 33+ AGSL/RenderNode GPU; API 26–32 GLES 3 GPU) replayers **host-generic** — no keyboard-only assumptions in the core decoder/renderer.
2. **Mew-First Pipeline**:
   - First-party built-in skins (`current`, `classic`, `pixel`, `centenary`, `glyph`) and imported `@meow 8.0` themes go through `meowpuut-script` (parse → check → fold/expand → optional T1 `view` evaluation) directly into `meowpuut_script::drawlist` (`MDL1`).
   - Legacy `@meow <= 6.0` / `theme.json` themes enter via a compatibility adapter into the exact same `MDL1` builder.
   - Zero native-only powers: sculpted keycap profiles/skirts/rims, `glyph` world scenes (`meowpuut-glyph`), coupled 2D press springs, hallmark seals, and particles are Mew capabilities with explicit budgets.

---

## 2. Coordinate Space, Units, Endianness & Colour Space

- **Endianness**: Little-endian everywhere (`u16`, `u32`, `i32`, IEEE-754 `f32`, `f64`).
- **Coordinate Space**: Logical points (`pt`), origin `(0, 0)` at top-left, `+x` right, `+y` down, angles in clockwise radians (`0` = `+x` right, `pi/2` = `+y` down). Physical pixel coordinate `px = pt * scale` (canonical keyboard parity: `402 x 297 pt` at `scale = 3.0` -> `1206 x 891 px`; `classic` is `402 x 299 pt` -> `1206 x 897 px`).
- **Colours**: `u32` straight-alpha sRGB8 `0xRRGGBBAA`:
  - `R = (c >> 24) & 0xFF`, `G = (c >> 16) & 0xFF`, `B = (c >> 8) & 0xFF`, `A = c & 0xFF`.
- **Blending & Gradients**: Interpolated and composited in **premultiplied sRGB** space:
  - Convert stop/source colour `(r, g, b, a)` in `[0, 1]` to premultiplied `(r*a, g*a, b*a, a)`.
  - Mode numbers and their Mew names (`draw.blend(...)`, `PARTICLES.blend`, `EMITTER.blend`) are `drawlist::BlendMode::{from_name, name}`; the Rust variant names (`SrcOver`, `PlusLighter`, `DstOut`) are not Mew names.
  - `0 "normal"` (`SrcOver`): `out = src_pre + dst_pre * (1.0 - src_a)`.
  - `1 "clear"`: `out = (0, 0, 0, 0)` inside shape coverage `cov`: `dst' = dst_pre * (1.0 - cov)`.
  - `2 "add"` (`PlusLighter`): `out = min(1.0, dst_pre + src_pre)`.
  - `3 "erase"` (`DstOut`): `out = dst_pre * (1.0 - src_a)`.
  - `4..15` (version ≥ 2): `"multiply" "screen" "overlay" "darken" "lighten" "dodge" "burn" "hardLight" "softLight" "difference" "exclusion" "mask"`, formulas in [CANVAS.md](CANVAS.md) §8.6.
  - **GPU Target Rule**: Bind non-sRGB-converting targets (`MTLPixelFormat.bgra8Unorm` / `rgba8Unorm` on Metal, unencoded `GL_RGBA8` on GLES3, standard sRGB `RenderNode` on Android) so hardware does **not** apply a linear-to-sRGB curve on top of sRGB values.

---

## 3. Binary Wire Layout (`MDL1` Versions 1–5)

### 3.1 File Header (16 bytes)

| Offset | Type | Name | Meaning |
| --- | --- | --- | --- |
| `0..4` | `[u8; 4]` | `magic` | `"MDL1"` (`0x4D, 0x44, 0x4C, 0x31`) |
| `4..6` | `u16` | `version` | `1`–`4` (§3.5) |
| `6..8` | `u16` | `op_count` | Total number of ops in stream |
| `8..12` | `u32` | `byte_len` | Exact byte length of stream (header + all ops), multiple of 4 |
| `12..14` | `u16` | `view_w_q` | `round(view_w_pt * 8.0)` (`view_w_pt = view_w_q / 8.0`) |
| `14..16` | `u16` | `view_h_q` | `round(view_h_pt * 8.0)` (`view_h_pt = view_h_q / 8.0`) |

### 3.2 Instruction Header (4 bytes)

| Offset | Type | Name | Meaning |
| --- | --- | --- | --- |
| `+0` | `u8` | `opcode` | Instruction code |
| `+1` | `u8` | `flags` | Per-opcode flags (undefined bits MUST be 0) |
| `+2..4` | `u16` | `size_bytes` | **Total op size including this 4-byte header** (`>= 4`, multiple of 4) |
| `+4..size_bytes` | `u8[]` | `payload` | `payload_len = size_bytes - 4` bytes (zero-padded to 4-byte boundary) |

### 3.3 Common Fill Extension (`ext` on `0x02..0x05`, `0x07`, `0x08`)

- `flags & 0x01 != 0` (**Outline**): append `f32 outline_width` (+4 bytes); strokes border of width `outline_width` instead of solid fill.
- `flags & 0x02 != 0` (**2-Stop Linear Gradient**): append `u32 color_to, f32 angle_rad` (+8 bytes; follows `outline_width` if both bit 0 and bit 1 are set). Direction vector `(dx, dy) = (cos(angle_rad), sin(angle_rad))` projected across shape bounding box (`angle = pi/2` is top-to-bottom).
- `flags & 0x04 != 0` (`0x03 RRECT` only): continuous superellipse (`squircle`, $p=4$) corners.

### 3.4 Opcode Table (Exact Offsets Relative to Op Start `+0`)

| Op | Name | `size_bytes` | Payload fields (starting at `+4`) |
| --- | --- | --- | --- |
| `0x01` | `CLEAR` | `8` | `u32 color` |
| `0x02` | `RECT` | `24 + ext` | `f32 x, y, w, h`, `u32 color`, `[ext]` |
| `0x03` | `RRECT` | `28 + ext` | `f32 x, y, w, h, r`, `u32 color`, `[ext]` |
| `0x04` | `CIRCLE` | `20 + ext` | `f32 cx, cy, r`, `u32 color`, `[ext]` |
| `0x05` | `ELLIPSE` | `24 + ext` | `f32 cx, cy, rx, ry`, `u32 color`, `[ext]` |
| `0x06` | `LINE` | `28` | `f32 x0, y0, x1, y1, width`, `u32 color` |
| `0x07` | `TRI` | `32 + ext` | `f32 x0, y0, x1, y1, x2, y2`, `u32 color`, `[ext]` |
| `0x08` | `POLY` | `12 + 8*n + ext` | `u16 n (3..16)`, `u16 pad(0)`, `n * (f32 x, f32 y)`, `u32 color`, `[ext]` |
| `0x09` | `ARC` | `32` | `f32 cx, cy, r, a0, a1, width`, `u32 color` |
| `0x0A` | `TEXT` | `24 + align4(len)` | `f32 x, y, size`, `u32 color`, `u8 align (0=L,1=C,2=R)`, `u8 weight (0=light,1=reg,2=med,3=semibold; 4=bold from version 4)`, `u16 len`, `u8 utf8[len]` (`flags`: `bits 0..1` baseline `0=alpha,1=mid,2=top`; `bits 2..4` family `0..4`; `bit 5` pixel atlas; `bit 6`, version 4: `f32 spacing` follows the padded text, pt after every letter, the last one too) |
| `0x0B` | `SPRITE` | `24` | `u16 sprite_id`, `u16 sprite_flags (bit0=flipX)`, `f32 cx, cy, scale, rot` |
| `0x0C` | `CAT` | `24` | `u8 who (0=mimimo,1=momo)`, `u8 pose (0..12)`, `u16 cat_flags (bit0=flipX, bits1..3=style)`, `f32 cx, cy, size, rot` |
| `0x0D` | `ICON` | `24` | `u16 icon_id`, `u16 icon_flags`, `f32 cx, cy, size`, `u32 color` (`0..30` Mew icons; `0x80..0x89` keyboard icons: `shift, shiftFill, caps, delete, return, globe, emoji, dismiss, dict, search`) |
| `0x0E` | `SHADE` | `24` | `u16 shader_id`, `u16 pad(0)`, `f32 x, y, w, h` |
| `0x10` | `PUSH` | `4` | *(none)* — pushes transform, alpha, clip, blend, anim state (max depth 8) |
| `0x11` | `POP` | `4` | *(none)* — pops state |
| `0x12` | `XFORM` | `28` | `f32 a, b, c, d, tx, ty` (`x' = a*x + c*y + tx`, `y' = b*x + d*y + ty`; inside `PUSH..POP`) |
| `0x13` | `ALPHA` | `8` | `f32 alpha (0..1)` (multiplies current alpha; inside `PUSH..POP`) |
| `0x14` | `CLIP` | `20` | `f32 x, y, w, h` (intersects current clip; max clip depth 4; inside `PUSH..POP`) |
| `0x20` | `LIVE_CLOCK` | `24` | `f32 x, y, size`, `u32 color`, `u8 fmt`, `u8 align`, `u8 weight`, `u8 baseline` |
| `0x21` | `LIVE_TIMER` | `32` | `f32 x, y, size`, `u32 color`, `f64 until`, `u8 align`, `u8 weight`, `u16 pad(0)` |
| `0x22` | `LIVE_PROGRESS` | `40` | `f32 x, y, w, h`, `u32 color`, `f64 from`, `f64 until`, `u32 pad(0)` |
| `0x30` | `A11Y` | `12 + align4(len)` | `u16 len (<=192)`, `u8 has_val`, `u8 pad(0)`, `i32 val`, `u8 utf8[len]` |
| `0x40` | `GRAD_LINEAR` | `44 + 8*stops` | `f32 x, y, w, h, param`, `f32 x0, y0, x1, y1`, `u8 shape_kind`, `u8 stops (2..8)`, `u16 stroke_w_q64 (0=fill)`, `stops * (u32 color, f32 t)` |
| `0x41` | `GRAD_RADIAL` | `44 + 8*stops` | `f32 x, y, w, h, param`, `f32 cx, cy, rx, ry`, `u8 shape_kind`, `u8 stops (2..6)`, `u16 pad(0)`, `stops * (u32 color, f32 t)` |
| `0x42` | `SILHOUETTE` | `44` | `f32 x, y, w, h, param`, `u32 color`, `f32 stroke_w, dash_on, dash_off`, `u8 shape_kind`, `u8 stroke_mode (0=fill,1=center,2=inset)`, `u16 pad(0)` |
| `0x43` | `SHADOW_DROP` | `44` | `f32 x, y, w, h, param`, `f32 dx, dy, blur_radius`, `u32 color`, `u8 shape_kind`, `u8 part (0 whole, 1 only around the shape; 2 = inside it, version 4)`, `u16 pad(0)` |
| `0x44` | `MATERIAL_BACKDROP` | `32` | `f32 x, y, w, h, param`, `u32 tint_color`, `u8 mat_kind (0..4)`, `u8 shape_kind`, `u8 blur_px`, `u8 mat_flags (bits0..1=strength, bit2=dark)` |
| `0x45` | `GLYPH_RUN` | `28 + 12*count` | `f32 size`, `u32 ink_color, halo_color`, `u8 atlas_id (0=ref/sys,1=pixel12)`, `u8 family`, `u8 weight`, `u8 halo_mode (0..2)`, `u16 count (1..4096)`, `u16 run_flags (bit0=center)`, `f32 halo_param`, `count * (u32 cp, f32 x, f32 y)` |
| `0x46` | `PIXEL_BITS` | `28 + align4(bits)` | `f32 x, y, bit_size`, `u32 ink_color, halo_color`, `u8 cols (1..64)`, `u8 rows (1..64)`, `u8 halo_bits`, `u8 bit_flags`, `u8 bits[ceil(cols*rows/8)]` (MSB first) |
| `0x47` | `BLEND_MODE` | `8` | `u8 mode (0..3; 0..15 from version 2)`, `u8 pad[3]` (inside `PUSH..POP`) |
| `0x48` | `SHADE_RECT` | `48` | `u16 shader_id`, `u8 shape_kind`, `u8 shade_flags (bit0=isUtil)`, `f32 x, y, w, h, param`, `f32 u0, v0, u1, v1`, `u32 key_color` |
| `0x49` | `SHADER_DEF` | `20 + align4(len)` | `u16 shader_id`, `u8 shader_kind (0..5 builtin, 16 Mew src)`, `u8 opacity_u8`, `u32 accent`, `u16 speed_q8, intensity_q8, scale_q8, code_len`, `u8 utf8[code_len]` |
| `0x4A` | `PATH_BEZIER` | `16 + align4(v) + 8*p` | `u32 color`, `f32 stroke_w (0=fill)`, `u16 verb_count (<=64), point_count (<=192)`, `u8 verbs[align4(v)] (0=M,1=L,2=Q,3=C,4=Z)`, `p * (f32 x, f32 y)` |
| `0x4B` | `PATH_EX` (v2) | `32 + align4(v) + 8*p + tail` | `+4 u32 color`, `+8 f32 stroke_w (0 = fill)`, `+12 u8 fill_rule (0 nonzero, 1 evenodd)`, `+13 u8 cap (0..2)`, `+14 u8 join (0..2)`, `+15 u8 dashed (0/1)`, `+16 f32 miter_limit (1..10)`, `+20 f32 dash_on`, `+24 f32 dash_off`, `+28 u16 verb_count (1..1024)`, `+30 u16 point_count (<=3072)`, `+32 u8 verbs[align4(v)]`, then `p * (f32 x, y)`, then the tail in flag order (§3.8) |
| `0x4C` | `TEXT_BOX` (v2) | `44 + align4(2*n) + 12*s + align4(len)` | `+4 f32 x, y, w, h, size, line_h`, `+28 u32 color`, `+32 u8 align, valign, weight, family, line_n (1..32), overflow, span_n (0..8), pad`, `+40 u16 len (<=1024)`, `+42 u16 pad`, then `u16 line_start[line_n]`, `span_n * (u16 start, end, u32 color, u8 weight, style, u16 pad)`, `u8 utf8[len]` (LANGUAGE §16.4b) |
| `0x4D` | `IMAGE` (v2) | `48` | `+4 u16 slot (0..3; 0..19 from v3)`, `+6 u8 fit (0..2)`, `+7 u8 sampling (0..1)`, `+8 f32 x, y, w, h`, `+24 f32 u0, v0, u1, v1`, `+40 f32 alpha`, `+44 f32 radius` |
| `0x4E` | `IMAGE_DEF` (v2) | `44` | `+4 u16 slot`, `+6 u16 w_px`, `+8 u16 h_px`, `+10 u16 pad`, `+12 u8 sha256[32]`; once per used slot, before its first `IMAGE` |
| `0x4F` | `PARTICLES` (v2) | `20 + 16*n` | `+4 u8 shape (0 circle, 1 square, 2 sprite, 3 image)`, `+5 u8 blend (0..15)`, `+6 u16 count (1..512)`, `+8 u16 ref`, `+10 u16 pad`, `+12 u32 color0`, `+16 u32 color1`, then `n * (f32 x, y, size, t)` |
| `0x50` | `ANIM_KEY` | `72` | `u16 key_index`, `u8 press_style`, `u8 press_effect`, `f32 cx, cy, w, h, norm_x, norm_y, release_ms, press_scale, sink_depth, stiffness, damping, neighbor_ripple, edge_tilt`, `u32 rest_fill, pressed_fill, glow_color` (`flags`: `bits0..2` particle_kind, `bits3..4` density; inside `PUSH..POP`) |
| `0x51` | `ANIM_AMBIENT` | `32` | `u8 anim_kind (0..6; v3: 0..14)`, `u8 bind_signal (0..4; v3: 0..7)`, `u16 pad(0)`, `f32 pivot_x, pivot_y, speed, amplitude, phase, reactivity` (inside `PUSH..POP`) |
| `0x52` | `ANIM_TELEMETRY` | `28` | `u8 key_light, return_trig, space_trig, particle_kind`, `u32 effect_color, secondary_color`, `f32 intensity, duration_ms, particle_density` |
| `0x53` | `LAYER_REGION` | `28` | `u8 region_id (0..3)`, `u8 region_flags (bit0=animated)`, `u16 op_span`, `f32 x, y, w, h`, `u32 content_hash` |
| `0x54` | `ANIM_ENTRY` | `36` | `u16 key_index`, `u16 pad(0)`, `f32 duration_ms, from_dx, from_dy`, `f32 x, y, w, h` (group bounds at rest, for damage; `flags = 0`; inside `PUSH..POP`; admitted in version 1 like `0x50..0x53`. A replayer that predates it rejects the whole list (§3.5 rule 3, replacing the old "skip by `size_bytes`" note), so the builder emits it only once all three replayers decode it; the Mew VM may not emit it, E-MBC-027) |

### 3.5 List Versions & the Unknown-Opcode Rule (normative, all three replayers and Core)

| `version` | Adds | Phase |
| --- | --- | --- |
| `1` | `0x01..0x0E`, `0x10..0x14`, `0x20..0x22`, `0x30`, `0x40..0x4A`, `0x50..0x54` | shipped |
| `2` | `0x4B..0x4F`; `BLEND_MODE` modes `4..15` | shipped (`drawlist::VERSION_V2`) |
| `3` | `0x55..0x5D` (§3.6–§3.7); the extensions of existing ops in §3.8; image slots `4..19` | P1 |
| `4` | `0x5F POSE`, `0x60 RIG`, `0x61 FIELD`; shadows inside a shape; `TEXT` bold and letter spacing (§3.9) | skin packs (`VERSION_V4`) |
| `5` | `0x5E BLUR_GROUP`; `SHADER_DEF` flag `samples_deck` (§3.10) | P2, not shipped |

1. The builder writes the **lowest** version that covers every op and extension it emitted (a list with no v2+ feature stays version 1, byte-identical to before).
2. A replayer rejects a header `version` outside `1..=max` it supports (Core: `validate_with_max_version`; `validate()` and `MKD_MDL_VERSION_MAX` are `4`; a version-5 header and `0x5E` are rejected).
3. **Unknown opcode = reject the whole list.** An opcode not listed for the header's version (every value outside the table above for that version, including `0x00`, `0x0F`, `0x15..0x1F`, `0x23..0x2F`, `0x31..0x3F`, `0x61..0xFF`, and a later version's ops) rejects the list on Core, iOS, Android and wasm. Core reports `ValidateError::UnknownOpcode` (`mkd_*` code `-26`). This replaces the earlier "skip unknown ops by `size_bytes`" rule (LANGUAGE.md §16.4 rule 4), matches what iOS already did (`Mdl1Decoder`), and means a replayer never draws half a theme.
4. A rejected list goes down the fallback chain (THM.md §4): the THM static snapshot (an MDL1 v2 list), then the built-in default. Never a partial replay.
5. Ops `0x55..0x61` are `keyboard.theme` only: the Mew VM emitting one is `E-MBC-027` (as `0x54`).
6. Budgets that the validator enforces per list (version ≥ 3): `EMITTER` ≤ 4 with `Σ count` ≤ 128; `ANIM_TELEMETRY` ≤ 2; `REACT` ≤ 1; `TRANSITION` ≤ 1 per `kind`; `POPOVER_STYLE` ≤ 1 per `target`; `TIMELINE` ≤ 32 and ≤ 1 per scope; `KEY_FX` ≤ 1 per scope; `BLUR_GROUP` ≤ 1 (version 5); `POSE` ≤ 1024 and `RIG` ≤ 8 (version 4). Over a count → `ExceedsHostLimit`; any field out of range → `BadPayloadSize`.

### 3.6 Shared Enums (version ≥ 3)

**Trigger** (`TIMELINE.trigger`, `EMITTER.trigger`, `REACT.when`, THM `FEEL` cue `event`):

| value | name | age source in `MKDFrameState2` (§13.3) |
| --- | --- | --- |
| `0` | `always` | `clock_ms` (only with `TIMELINE.mode = live` or a continuous `EMITTER`) |
| `1` | `appear` | `appear_age_ms` |
| `2` | `anyKey` | `key_age_ms` |
| `3` | `letter` | `letter_age_ms` (role character) |
| `4` | `space` | `space_age_ms` |
| `5` | `return` | `return_age_ms` |
| `6` | `delete` | `delete_age_ms` |
| `7` | `candidatePick` | `pick_age_ms` |
| `8` | `modeChange` | `mode_age_ms` |
| `9` | `idle` | `idle_age − threshold` (`REACT.when` only) |
| `10` | `react` | the age of the `REACT` row that last fired it (`TIMELINE`/`EMITTER` only) |

An age `< 0` means the event has not happened since the keyboard appeared.

**Easing** (`TIMELINE` keys, `TRANSITION`, `POPOVER_STYLE.rise_curve`): `0 linear`, `1 in`, `2 out`, `3 inOut`, `4 spring`, `5 bounce` (formulas = LANGUAGE.md §11.2 `ease(kind, t)`), `6 hold` (value of the segment start until the next key).

**PressStyle** (`ANIM_KEY.press_style`, `KEY_FX.press_style`): `0 tint`, `1 scale`, `2 glow`, `3 stepped`, `4 open` (the order of `keycap style: … press`).

### 3.7 Version 3 Ops (P1)

All offsets are relative to the op start (`+0` = opcode); payload starts at `+4`. Floats must be finite; `reserved` bytes must be 0.

| Op | Name | `size_bytes` | Scoped | Fields |
| --- | --- | --- | --- | --- |
| `0x55` | `SHADE_KEYS` | `12 + 36*n` | no | `+4 u16 shader_id`, `+6 u16 n (1..64)`, `+8 u32 reserved`, then `n` instances (below). Several per list (iPad decks over 64 keys). Replaces per-key `SHADE_RECT`; covers the key **face** only. |
| `0x56` | `KEY_FX` | `28` | yes | `+4 u16 key_index`, `+6 u8 press_style (PressStyle)`, `+7 u8 fx_flags (bit0 face_only: sink the face, keep the skirt; bit1 legend_glow)`, `+8 f32 scale_x (0.85..1.15)`, `+12 f32 scale_y (0.85..1.15)`, `+16 u32 pressed_text (0 = unchanged)`, `+20 u32 glow_color`, `+24 f32 glow_radius (0..24)`. Must follow an `ANIM_KEY` with the same `key_index` in the same scope. Replaces the `KEY_PLATE_BEGIN` draft. |
| `0x57` | `EMITTER` | `48` | no | `+4 u8 kernel (1 petal, 2 sparkle, 3 snow, 4 heart, 5 star, 16 Mew fn)`, `+5 u8 trigger (0, 2..7, 10)`, `+6 u8 shape (0 circle, 1 square, 2 sprite, 3 image)`, `+7 u8 blend (0..15)`, `+8 u16 count (1..128)`, `+10 u16 shader_id (kernel 16: the SHADER_DEF holding pos/look; else 0)`, `+12 f32 life_ms (50..4000)`, `+16 f32 size (0.5..short side/4)`, `+20 f32 speed (0..2000 pt/s)`, `+24 f32 spread (0..2π)`, `+28 u32 palette[4]`, `+44 u16 key_filter (0xFFFF = any key)`, `+46 u8 origin (0 hit point, 1 key centre, 2 view centre, 3 bar centre)`, `+47 u8 ref (sprite < 16 or image slot; 0 for circle/square)`. Replaces `PARTICLE_COLORS`. |
| `0x58` | `TIMELINE` | `16 + Σ(4 + 12*k_i)` | yes | `+4 u8 track_count (1..4)`, `+5 u8 trigger (Trigger, not 9)`, `+6 u8 mode (0 once, 1 live)`, `+7 u8 origin (0 scope centre, 1 newest hit, 2 newest hit's x with the scope centre's y, 3 scope moved onto the newest hit; §6 item 8)`, `+8 f32 period_ms (live 16..60000; once 0)`, `+12 f32 horizon_ms (once 1..10000; live 0)`, then tracks (below). `mode = live` ⇔ `trigger = 0`. Replaces `CAT_STAGE`, `IMAGE_SEQ`. |
| `0x59` | `REACT` | `8 + 4*r` | no | `+4 u8 row_count (1..32)`, `+5 u8 idle_q[3]` (pause thresholds in 0.1 s, `3..100`, `0` = unused; used entries first and strictly increasing), then `r` rows of `u8 when (2..9)`, `u8 when_arg (idle: threshold index 0..2; else 0)`, `u8 do (0 timeline, 1 emitter, 2 cat pose)`, `u8 do_arg` (timeline/emitter: ordinal among the list's `TIMELINE`/`EMITTER` ops with `trigger = 10`, in list order; cat pose: bits 0..3 pose 0..12, bit 7 who 0 米米莫 / 1 莫莫, bits 4..6 = 0). No sound actions. |
| `0x5A` | `TRANSITION` | `20` | no | `+4 u8 kind (0 appear, 1 dismiss, 2 mode)`, `+5 u8 style (0 fade, 1 slide, 2 scale, 3 iris, 4 wipe)`, `+6 u8 easing`, `+7 u8 reserved`, `+8 f32 duration_ms (16..400)`, `+12 f32 dx`, `+16 f32 dy`. Visual only: the first frame already takes touches. Whether `dismiss` can play is an M0 question. |
| `0x5B` | `POPOVER_STYLE` | `52` | no | `+4 u8 target (0 balloon, 1 alternates, 2 langmenu)`, `+5 u8 shape (ShapeKind)`, `+6 u8 rise_curve (Easing)`, `+7 u8 pop_flags (bit0 tail joins the key, bit1 follow key angle)`, `+8 f32 param`, `+12 u32 fill`, `+16 u32 fill_to`, `+20 u32 text_color`, `+24 u32 highlight_fill`, `+28 u32 shadow_color`, `+32 f32 shadow_dx`, `+36 f32 shadow_dy`, `+40 f32 shadow_blur (0..32)`, `+44 f32 rise_ms (0..400)`, `+48 u16 shader_id (0 none)`, `+50 u16 reserved`. Characters, order and count stay with the host; the iOS system input-mode list cannot be skinned. Replaces `BALLOON_STYLE`/`POPUP_STYLE`. |
| `0x5C` | `CLIP_PATH` | `12 + align4(v) + 8*p` | yes | `+4 u8 fill_rule (0 nonzero, 1 evenodd)`, `+5 u8 reserved[3]`, `+8 u16 verb_count (1..1024)`, `+10 u16 point_count (≤ 3072)`, `+12 u8 verbs[align4(v)]` (as `PATH_EX`), then `p * (f32 x, y)`. Counts toward clip depth 4 and the per-list path-point budget shared with `PATH_EX`. Stencil clip (iOS memoryless). |
| `0x5D` | `GRAD_CONIC` | `44 + 8*s` | no | `+4 f32 x, y, w, h, param`, `+24 f32 cx, cy`, `+32 f32 start_angle`, `+36 u8 shape_kind`, `+37 u8 stops (2..8)`, `+38 u16 stroke_w_q64 (0 = fill)`, `+40 f32 span (0 < span ≤ 2π)`, `+44 stops * (u32 color, f32 t)`. |

`SHADE_KEYS` instance (36 B, offsets within the instance): `0 f32 cx`, `4 f32 cy`, `8 f32 w`, `12 f32 h`, `16 f32 angle`, `20 f32 param`, `24 u8 shape (ShapeKind)`, `25 u8 role (0..3)`, `26 u8 row`, `27 u8 col`, `28 u16 key_index`, `30 u16 inst_flags (bit0 isUtil)`, `32 u32 key_color`. `pressUV`/`pressAge` come from `MKDFrameState2.touches` by `key_index`.

`TIMELINE` track: `+0 u8 channel`, `+1 u8 key_count (2..16)`, `+2 u16 reserved`, then `key_count` keys of 12 B: `+0 f32 t_ms`, `+4 value` (`f32` for channels 0..5; `u32` for 6..8), `+8 u8 easing`, `+9 u8 reserved[3]`. Channels: `0 tx`, `1 ty` (pt), `2 rot` (rad), `3 sx`, `4 sy`, `5 alpha (0..1)`, `6 tint` (`0xRRGGBBAA`), `7 catPose` (0..12, applies to the scope's `CAT` ops), `8 imageFrame` (0..255, applies to the scope's `IMAGE` ops). Each channel at most once per `TIMELINE`; the first key's `t_ms = 0`; `t_ms` non-decreasing; the last key ≤ `horizon_ms` (once) or ≤ `period_ms` (live).

### 3.8 Version 3 Extensions of Existing Ops

| Op | Extension |
| --- | --- |
| `ANIM_AMBIENT 0x51` | `anim_kind` `7 scroll`, `8 flicker`, `9 hue`, `10 level`, `11 squash`, `12 aim`, `13 dial`, `14 near`; `bind_signal` `5 idleAge`, `6 tapPulse`, `7 lastHit` (math §6 item 6). Kinds 13 and 14 read the same six fields as every ambient (`pivot_x`, `pivot_y`, `speed`, `amplitude`, `phase`, `reactivity`) but with their own meaning, and are validated: finite fields, `phase` 0..2000, `reactivity` 0..64; `dial` needs `bind_signal ≠ 0` and `speed`, `amplitude` within ±2π; `near` needs `bind_signal = 0` and `speed`, `amplitude` within 0..1. Versions 1–2 keep kind `0..6`, bind `0..4`. |
| `ANIM_TELEMETRY 0x52` | At most 2 per list. `particle_kind` (`+7`) and `particle_density` (`+24`) must be 0: particles are `EMITTER` now. |
| `ANIM_KEY 0x50` | `flags` bits 0..4 (particle kind/density) must be 0, for the same reason. |
| `GLYPH_RUN 0x45` | `atlas_id` (`+16`) `2` = the theme SDF atlas (THM `FONT`). Versions 1–2: `0..1`. |
| `PATH_EX 0x4B` | Tail after the points, in flag order: bit 1 two-stop gradient (8 B: `u32 color_to`, `f32 angle`); bit 2 feather (4 B: `f32 feather_pt`, 0.25..16); bit 3 path shadow (16 B: `u32 color`, `f32 dx`, `f32 dy`, `f32 blur` 0..32); bit 4 per-subpath gradient (12 B per `M` verb, in order: `u32 color`, `u32 color_to`, `f32 angle`). Bits 1 and 4 are exclusive. Bits 2..4 need version 3. Bit 5 (version 4, needs bit 3; no tail): the shadow falls inside the path. |
| `SHADER_DEF 0x49` | New uniforms for kind 16: `idleAge` (s), `transitionAge` (s), `env` (`vec4` = `daypart, season, weather, festival` codes of `MKDEnv`). Definitions in §13.3. |
| `IMAGE 0x4D` / `IMAGE_DEF 0x4E` | `slot` `0..19` (was `0..3`). The `keyboard.theme` decode cap rises from 4 MiB to 6 MiB (`host/table.rs` `image_bytes`; C5a). 9-slice key skins are 9 `IMAGE` ops from the builder. `motionBg` is a streamed asset, below. |

**Streamed animated images (`IMAGE_DEF` kind, `motionBg`).** `IMAGE_DEF +10` is `u16 kind` (it was reserved 0):

| kind | meaning |
| --- | --- |
| `0` | a still image |
| `1` | an animated asset (`gif`, `webp`; its hash is the `sha256`, the file is the THM's `ASST` kind 3) the host plays **as a stream** |

For kind 1, `w_px`/`h_px` are one decoded frame, the longest side at most **480** (`STREAM_IMAGE_MAX_SIDE`); version 3; any other kind (a high byte included) is `BadPayloadSize`, and a version-2 header with a kind is rejected whole. The `IMAGE` that draws it takes `u0,v0,u1,v1 = 0,0,1,1` (the whole frame: there is no atlas and no `imageFrame` timeline). Core never unrolls the frames into a sheet.

**A theme that must stand still never asks a host to pick a frame.** Reduce Motion, the lite tier and a sensitive field name a *still image* instead: when the main app compiles the theme it decodes the asset (`gif`, `image-webp`; the `motion-decode` feature, never in the keyboard extension), and makes the theme's `rest` frame an ordinary image of its own (`ASST` kind 0, its id the `host::pixel_id` of the pixels, a PNG kept beside the THM, `CompiledThm::stills`). The builder then writes a plain kind 0 `IMAGE_DEF` for it. (An earlier draft had a "held" kind 2 that asked the host to stop on a frame; `AnimatedImageDrawable` cannot seek, and nothing had shipped, so it is gone.) A build straight from source, before any compile made the still, draws no background image when it must stand still.

**Replay** (kind 1): the host keeps **two decoded frames resident at most** (`2 * w * h * 4` B, at most 1.8 MiB at 480 x 480; M0 measured +1.3-1.8 MiB on Android) and releases them with the keyboard. iOS: `CGImageSource` (`CGImageSourceCreateImageAtIndex` per frame, `kCGImageSourceShouldCache: false`, a `CADisplayLink`-paced index; no `UIImage.animatedImage`, which decodes every frame). Android: `ImageDecoder.decodeDrawable` giving an `AnimatedImageDrawable` (as `CustomSkinLoader`), `start()`, `setRepeatCount(INFINITE)`. The scrim is an ordinary `SILHOUETTE` after the `IMAGE`. The reference raster has no decoder: it draws the image table's pixels for the slot (the first frame when the caller binds them), else the neutral placeholder.

**The compile-time reading is bounded** (the file is a stranger's): at most 8 MiB, 240 frames, 480 x 480 a frame and the `px` the theme declares, 64 MiB of decoded pixels in all; anything past a limit is refused (`E-MOTION-ASSET`), never a panic. The flicker gate watches the file's own frames pixel by pixel (cropped into the keyboard's boxes, over the real deck, 2 s at least; `FEEL-ENV.md` §4); the author's `fps`/`delta` are shown only.

### 3.9 Version 4 (motion Core works out)

| Op | Name | `size_bytes` | Scoped | Fields |
| --- | --- | --- | --- | --- |
| `0x5F` | `POSE` | by kind | yes | `flags` = kind: `0` a whole key, `1` one layer of a key (or, with driver `4`, whatever goes over when the bar fills: the key number is then 0 or 1, the answer to "does the bar offer words"), `2` something a new list may put elsewhere, `3` a piece of a puppet (its sixth float is the number of its `RIG`; three more channels and four more floats follow when it also moves sideways, widens or shows only within a range of a channel), `4` a knot that ties one end of a rope to the scope (moves nothing), `5` a piece of a rope (takes the line from (0, 0) to (1, 0) onto it; the rope lives in the lengths of the scope its first piece is in, and the first piece says how long and heavy it is and how long it swings), `6` one of up to five things that pile up as words are chosen, `8` a layer of a key that jumps during one span of its press, `9` a layer that shows by how often a word was picked (`drawlist::steps`). At most 4 ropes |
| `0x60` | `RIG` | variable | no | How one puppet rests and moves: moments, springs, rules, clips; 12 channels. Draws nothing. The first in the list is puppet 0, the next puppet 1, up to 8. |
| `0x61` | `FIELD` | variable | no | The page a deck shader reads: the keys' frames, the boxes words stand in, and which inputs it reads. Draws nothing. At most 1. |

A `POSE` moves and fades the scope it is in. A host never reads either payload: the layout is `drawlist::pose` (`Pose`, `Rig`), and so is the arithmetic. It keeps one `Scene` per keyboard and

1. loads each new list into it (`mkd_scene_load`; what is moving goes on from where it was),
2. tells it what happened (`mkd_scene_tell`: key down at x, finger moved, key up, cancel, delete, pick, new line),
3. asks before a frame for all poses at once (`mkd_scene_frame`): one `a, b, c, d, tx, ty, alpha` per `POSE`, in list order.

At `POSE` number *n* a replayer multiplies the current transform by the affine and the current alpha by `alpha`; `alpha <= 0` skips to the scope's `POP`. An `IMAGE_DEF` in a skipped scope still counts: a slot is declared once, where it is first named, and a later scope may draw it. The answer also says how long the poses hold: `0` = ask again next frame, above `0` = ms until something moves by itself (the next blink, the next jump), below `0` = until the host tells it something. So a still keyboard draws nothing. A frame allocates no memory.

Without a scene (a picture in the app, the reference raster) each `POSE` is the identity with the alpha it has at rest.

**`FIELD`.** A deck shader with a live input (`LANGUAGE.md` §10.2) defines `mew_liveDeck` in its MSL, and has the uniforms `mew_deckSize` (pt), `mew_hits[8]`, `mew_hitKeys[8]`, `mew_stir` and `mew_field` in AGSL and GLSL. The host never reads the op: the same `Scene` gives it the numbers each frame (`mkd_scene_live`: 8 × 4, 8 × 4, 2 floats) and the picture (`mkd_scene_field`: RGBA8, top row first, 1 px a pt, sampled linear and clamped, not colour-managed, uploaded again only when its revision changes). In the picture R is the distance to the nearest word × 8; G the signed distance to the nearest key's frame × 8 + 128; B the key's kind × 16 + its number mod 16; A 255. Such a shader asks for no frames by itself: `mkd_scene_frame` answers 0 while something it reads changes. Without a scene the presses are empty and the host loads one for the picture.

**Shadows inside.** `SHADOW_DROP` part `2` and `PATH_EX` bit 5 draw the shadow the shape's own edge throws inward: coverage of the shape times one minus the blurred, moved shape. The blur is the same analytic one as outside (§4).

**What a sensitive field keeps.** `strip_hit_following` makes the poses say nothing about where a finger is: no neighbour is pushed, nothing is lifted, the layer that follows the finger is gone, `near` stays at rest, no layer comes up at the finger's end, nothing shows or counts the words chosen and the puppet does not react to keys; a `FIELD` keeps its page and has no presses. The pressed key's own face stays, as with `ANIM_KEY`.

### 3.10 Version 5 (P2, not shipped)

| Op | Name | `size_bytes` | Scoped | Fields |
| --- | --- | --- | --- | --- |
| `0x5E` | `BLUR_GROUP` | `24` | yes | `+4 f32 radius (0.5..24)`, `+8 f32 x, y, w, h` (the offscreen bounds). At most 1 per list; cached while nothing animates inside. Needs the M0 memory gate. |

`SHADER_DEF` `flags` bit 2 = `samples_deck` (version 5, `shader_kind = 16` only): the shader may sample the deck already drawn under it.

### 3.11 Cancelled Draft Ops

`ENV_PATCH`, `LEGEND_MAP`, `CAT_STAGE`, `IMAGE_SEQ`, `IMAGE_NINE`, `PARTICLE_COLORS`, `TEXT` family 5, `SOUND_DEF`, `HAPTIC_DEF`, `HOST_HINTS` are not opcodes. Sound and haptics live in THM `FEEL`; hints in THM `HINT`; env selects at build time (`pick`), so nothing patches a list.

---

## 4. `ShapeKind` Geometry & Analytic `SHADOW_DROP`

Shared across `GRAD_LINEAR (0x40)`, `GRAD_RADIAL (0x41)`, `SILHOUETTE (0x42)`, `SHADOW_DROP (0x43)`, `MATERIAL_BACKDROP (0x44)`, and `SHADE_RECT (0x48)` (`p` relative to box center `(x + w*0.5, y + h*0.5)`, `hw = w*0.5`, `hh = h*0.5`):

- `0 rect`: `q = abs(p) - (hw, hh)`; `sdf = length(max(q, 0)) + min(max(q.x, q.y), 0)`.
- `1 rrect`: `r = clamp(param, 0, min(hw, hh))`; `q = abs(p) - (hw - r, hh - r)`; `sdf = length(max(q, 0)) + min(max(q.x, q.y), 0) - r`.
- `2 squircle` (continuous corner, measured on the fixed-iOS captures; **r5 change**, r4 used $p=4$ over `r`, visibly squarer than iOS): `r = clamp(param, 0, min(hw, hh))`, `e = min(1.14 * r, min(hw, hh))`; for `q = abs(p) - (hw - e, hh - e)`: if `q.x > 0 && q.y > 0`, `sdf = e * ((q.x/e)^2.2 + (q.y/e)^2.2)^(1/2.2) - e`, else `sdf = max(q.x, q.y) - e`.
- `3 stepped` (`PixelOutline`, 20-vertex stepped corner polygon): `d = min(param, min(w, h) / 5.0)`. Each corner removes an L-step of `2*d` along the edge (depth `d`) and `d` at the inner step (depth `2*d`), identical to `MobileSkinViews.swift:PixelOutline`.
- `4 chamfer` (octagon): `c = min(min(w, h) * 0.28, max(4.0, param * 0.85))`; `d = max(max(abs(p.x) - hw, abs(p.y) - hh), (abs(p.x) + abs(p.y) - (hw + hh - c)) * 0.70710678)`.
- `5 wave` (`CandidateGlassShape.wave`): `amp = 0.065 * h`, `rad = max(1.0, hh - amp)`, `straight = max(1.0, w - 2*rad)`, `waves = max(2.0, round(w / 170.0))`; for `u = clamp((px - (x + rad)) / straight, 0, 1)`, `env = smoothstep(0, 0.12, u) * smoothstep(0, 0.12, 1 - u)`, `dy = -amp * sin(2*pi*waves*u) * env` shifts both top (`y + amp + dy`) and bottom (`y + h - amp + dy`) edges between semicircular caps of radius `rad`.
- `6 cloud` (`CandidateGlassShape.cloud`): stadium base `[y + 0.16*h, y + h]` with semicircular ends `rad = 0.42*h` and three top circular bumps `(x_frac, r_h, peak_h) = (0.15, 0.58, 0.00), (0.47, 0.75, 0.05), (0.77, 0.56, 0.07)` joined via quadratic `smoothMin(a, b, k = 0.10*h)`.
- **`7 top_rounded`** (docked keyboard platter `KeyboardHostBackdrop`): top-left and top-right continuous radius `r = clamp(param, 0, min(hw, h))`, square bottom-left and bottom-right corners.

**Analytic `SHADOW_DROP (0x43)`**:
Evaluate `d = sdf(shape, px - (x + dx, y + dy))`.
- Crisp shadow (`blur_radius <= 0.05`): `cov = clamp(0.5 - d * scale, 0.0, 1.0)`.
- Blurred shadow (`blur_radius > 0.05`): `sigma = max(0.25, 0.5 * blur_radius)`, `cov = 0.5 * erfc(d / (sigma * 1.41421356))`.
- If `shadow_flags & 1 != 0` (`cutout_interior`): multiply by `clamp(0.5 + sdf(shape, px - (x, y)) * scale, 0.0, 1.0)` so translucent caps stay clean inside.

---

## 5. Text, Glyph Atlases & Deterministic Metrics

1. **Pixel Atlas (`atlas_id = 1`)**: Core exports a single `256 x 256` R8 bitmap (`mkd_pixel_atlas_r8` + `mkd_lookup_pixel_glyph`) packed from `meowpuut-glyph`'s `MPGT` table (Cubic 11 + Fusion Pixel 12 + Supplement at native 12 px). Sampled with **nearest-neighbour** (`MTLSamplerMinMagFilter.nearest` / `GL_NEAREST`). Bit-identical across Rust, Metal, and AGSL/GLES3. A codepoint `mkd_lookup_pixel_glyph` misses (e.g. `與` U+8207, `，` U+FF0C) is rasterized by the host 1-bit (no AA) at 12 px from the bundled pixel fonts (Cubic 11 `pixel_a`, Fusion Pixel 12 `pixel_b`) into its dynamic shelf; a codepoint in neither is a build error naming the codepoint (no system-font fallback). (Records what iOS `Mdl1GlyphAtlas` and Android `MdlNativeBridge.packDynamicGlyph` do.)
2. **Proportional / UI Atlas (`atlas_id = 0`)**:
   - **Device runtime**: Platform rasterizes unique `(codepoint/cluster, font_family, weight, size_px)` into its shared R8 texture atlas on layout/candidate change and draws all glyphs in one instanced GPU call.
   - **Golden conformance**: Core exports a deterministic anti-aliased `512 x 512` R8 reference atlas (`mkd_ref_atlas_r8`) and deterministic advance width `mkd_text_width(utf8, len, size)` (`ASCII` proportional table + `1.0 * size` full-width CJK/kana) so golden comparisons do not drift across OS font rasterizers; `diff.py`'s 1 px glyph-edge mask handles device-font subpixel AA differences.
3. **Theme SDF Atlas (`atlas_id = 2`, version 3)**: the theme's own type, the `FONT` section of its THM (THM.md §5.4), 512 × 512 R8 pages sampled bilinear. The run is not centred (`run_flags` bit 0 = 0): each `(cp, x, y)` is the glyph's pen origin on the baseline, advancing by the table's `advance_q4 / 16 * size / em_px`. A glyph is drawn into a quad of `w_px × h_px` texels at `size / em_px`, its left edge `x_off` and its top edge `y_off` (above the baseline) at `em_px`. Coverage = `clamp(d + 0.5, 0, 1)` with `d = (texel / 255 - 0.5) * 2 * sdf_range_px * size / em_px` (the distance to the edge in target pixels, inside positive). `ink_color` fills; `halo_*` and `family` / `weight` are ignored. A run is only written when every character is in the atlas; the builder sets the others whole as `TEXT`. The static snapshot of a THM never uses atlas 2 (it stays version ≤ 2). Core's builder centres the line box at the text's centre line plus `0.38 * size` for the baseline (`builder/font.rs`). Reference: `meowpuut_glyph::font::FontAtlas::draw`; `crates/meowpuut-kdl/tests/font_ssim.rs` holds it to CoreText at SSIM ≥ 0.98.

---

## 6. Per-Frame Shared Animation Math (`MKDFrameState` — Zero Rebuild)

Replayers NEVER rebuild the `MDL1` list per frame while layout/candidates are unchanged. Instead, the GPU/replayer evaluates active `0x50..0x52` descriptors against `MKDFrameState` (`clock_ms`, `touches[4]`, `recent_hits[8]`, `energy`, `wpm`, `combo`, `tap_count`, `return_age_ms`, `space_age_ms`):

1. **Animated Clocks Never Pause While Visible**: `clock_ms` advances monotonically at display refresh rate whenever the keyboard is visible (never paused for idle timeout, typing, or OS Low Power Mode; paused only when hidden or Reduce Motion / user-selected 省電 tier).
2. **`ANIM_KEY (0x50)` Envelope & Coupled 2D Springs** (exact match to `UgcKinematicsSolver`):
   - Active touch slot matching `key_index`: while held (`up_ms < 0 && clock_ms >= down_ms`), `press_t = 1.0`; after release (`dt = clock_ms - up_ms >= 0`), `u = clamp(dt / max(1.0, release_ms), 0.0, 1.0)`, `press_t = (1.0 - u)^3`.
   - Coupled spring over `recent_hits` (`0 <= age_s < 0.85`):
     `omega = sqrt(clamp(stiffness, 80.0, 600.0))`, `zeta = clamp(damping, 0.25, 1.2)`, `omega_d = omega * sqrt(max(0.05, 1.0 - min(0.95, zeta*zeta)))`, `dist = hypot(norm_x - hit.x, (norm_y - hit.y) * 0.72)`.
     - Direct hit (`dist < 0.055`): `sink += sink_depth * exp(-0.55 * zeta * omega * age_s) * cos(0.65 * omega_d * age_s) * 0.75`.
     - Sympathetic neighbour (`0.055 <= dist < 0.36`, `t_loc = age_s - 0.13 * dist > 0`): `sink += sink_depth * 0.56 * neighbor_ripple * exp(-5.8 * dist) * exp(-0.52 * zeta * omega * t_loc) * sin(0.55 * omega_d * t_loc)`.
   - Inputs (matching `anim.rs` `eval_anim_key`): `release_ms = max(release_ms, 1.0)`, `press_scale = clamp(press_scale, 0.85, 1.05)`, `sink_depth = max(sink_depth, 0.0)`; `edge_tilt` and `glow_color` are carried but not evaluated (no tilt).
   - Total: base `dy = press_t > 0.5 ? sink_depth : sink_depth * press_t`; only when `stiffness > 0 && sink_depth > 0` is the spring added and clamped, `dy = clamp(dy + sink, -0.45 * sink_depth, 1.25 * sink_depth)` (otherwise `dy` stays the base, unclamped). `scale = (sink_depth > 0 ? clamp(1.0 - dy / 85.0, 0.92, 1.03) : 1.0) * mix(1.0, press_scale, press_t)`, fill colour `mix_srgb(rest_fill, pressed_fill, press_t)` inside the `PUSH..POP` key scope. The tint replaces only fills whose colour equals `rest_fill` (the plate: `SILHOUETTE` fill, `GRAD_LINEAR` fill stop 0, `SHADE*` key colour, `MATERIAL_BACKDROP` tint); other fills in the scope (skirt, sheen, legend plates) keep their own colour. (r5 clarification: the r4 reference raster tinted every fill.)
3. **`ANIM_AMBIENT (0x51)`**: `t = clock_ms * 0.001 * speed + phase`:
   - `1 breathe`: uniform scale `1.0 + 0.035 * amplitude * sin(t * 2.0)` around `(pivot_x, pivot_y)`.
   - `2 drift`: translate `(8.0 * amplitude * sin(t * 0.9), 5.0 * amplitude * cos(t * 0.7))`.
   - `3 pulse`: alpha multiplier `clamp(1.0 - 0.25 * amplitude * (0.5 - 0.5 * cos(t * 3.0)), 0.0, 1.0)`.
   - `4 spin`: rotate `t` rad around `(pivot_x, pivot_y)`.
   - `5 pendulum`: rotate `0.28 * amplitude * sin(t * 2.2)` rad around `(pivot_x, pivot_y)`.
   - `6 piston`: translate `(0.0, 6.0 * amplitude * abs(sin(t * 3.0)))`.
5. **`ANIM_ENTRY (0x54)`** (mdl1-residual-core): the newest touch slot on `key_index` that is held (`active && up_ms < 0 && clock_ms >= down_ms`) gives `u = clamp((clock_ms - down_ms) / max(duration_ms, 1.0), 0, 1)`; the group translates by `(from_dx, from_dy) * (1 - ease_out(u))`, where `ease_out` is Core Animation `easeOut` = `cubic-bezier(0, 0, 0.58, 1)` (`anim.rs` `ca_ease_out`: 24 bisection steps on x, then y). No held slot = at rest. `mkd_compute_damage` adds the bounds grown by `|from|` while the offset changes. The press balloon uses `(0, 2.5 pt)` over `60 ms` (iOS `KeyBalloonView` `previewRise`).
4. **`ANIM_TELEMETRY (0x52)`**: Evaluates `waveCross`, `radialWave`, `carriageSweep` (`450 ms`), `wideRipple` (`420 ms`), and up to 24 deterministic key particles; any hit older than `1000 ms` scrubs `hitUV = (-10, -10)` and `hitAge = 1e6` (`LANGUAGE.md` §8.6 rule 5).
6. **`ANIM_AMBIENT` version 3 kinds and binds** (evaluated with `MKDFrameState2`, §13.3; `t` as in item 3, `s` = the bind signal):
   - Binds: `5 idleAge` → `s = idle_age_s / 10` (`0..1`); `6 tapPulse` → `s = key_age_ms < 0 ? 0 : exp(-key_age_ms / 250)`; `7 lastHit` → `s = max(0, 1 - age_ms / 1000)` of the newest `recent_hits` entry with `0 <= age_ms < 1000`, else 0.
   - `7 scroll`: `(dx, dy) = amplitude * (pivot_x, pivot_y) * fract(t)` (here `pivot` is the travel per cycle; the builder draws the content twice for a seamless wrap).
   - `8 flicker`: `n = floor(t * 4)`, `r = hash32(n) / 2^32`, `alpha_mul = clamp(1 - 0.6 * amplitude * r, 0, 1)`. `hash32(n)` (PCG output, `u32` wrapping): `x = n * 747796405 + 2891336453; x = ((x >> ((x >> 28) + 4)) ^ x) * 277803737; x = (x >> 22) ^ x`. At most 4 changes/s, inside the flicker gate (LANGUAGE.md §16.4a) only if the compile-time gate (C8) passes.
   - `9 hue`: `hue_shift_rad = amplitude * π * sin(t)`, applied to every fill in the scope with the W3C `feColorMatrix type="hueRotate"` matrix on straight sRGB, clamped to `0..1` per channel.
   - `10 level`: `scale_y = clamp(amplitude * s, 0, 1)` about `(pivot_x, pivot_y)` (needs `bind_signal ≠ 0`).
   - `11 squash`: `k = 0.12 * amplitude * sin(t * 3)`, `scale_x = 1 + k`, `scale_y = 1 - k` about the pivot.
   - `12 aim`: with the newest hit inside 1000 ms at `(norm_x * view_w, norm_y * view_h)`, `rotation_rad = clamp(atan2(hy - pivot_y, hx - pivot_x), -π * amplitude, π * amplitude) * s(lastHit)`; no hit → 0.
   - `13 dial` (clamped-range rotation, e.g. a gauge needle): `lo = speed`, `hi = amplitude` (rad), `gain = reactivity`; `rotation_rad = lo + (hi - lo) * clamp(s * gain, 0, 1)` about `(pivot_x, pivot_y)`. `t` is not used. Signal `s` of bind `1..4` as kind 4's inputs (`tap_count * 0.25`, `wpm * 0.02`, `combo * 0.15`, `energy`), `5..7` as above. `s = 0` is the rest pose `lo`.
   - `14 near` (a level that falls off with the distance from the newest hit's x): `lo = speed`, `hi = amplitude` (both 0..1), `gain = reactivity`; with the newest hit inside 1000 ms, `d = (pivot_x / view_w - norm_x) * gain`, `f = max(0, 1 - age_ms / 1000)`, `scale_y = clamp(lo + (hi - lo) * exp(-d²) * f, 0, 1)` about `(pivot_x, pivot_y)`; no hit → `lo`. The builder places one op per bar column (`pivot_x` = the column's centre, `pivot_y` its base) so a Gaussian bump follows the hit.
   - **Smoothing (kinds 13, 14)**: `phase` is a time constant in ms (0..2000). A replayer keeps one value `v` per op instance, starting at the first frame's target, and each frame moves it `v += (target - v) * (1 - exp(-dt_ms / phase))`; `phase = 0` follows the target. The reference raster draws a still frame, so it draws the target. The smoothing is also what the flicker gate counts on (C8): a `near` swing `|hi - lo|` that survives the filter at 3 Hz, `|hi - lo| / sqrt(1 + (2π · 3 · phase / 1000)²)`, must be under a flash step (0.1); a `dial` changes no colour or alpha and is not judged.
   - **Sensitive field**: a builder never lets kind 14, or kind 13 on bind 7, follow a hit there; it writes `hi = lo` (the rest pose), and `TIMELINE` `origin` 1, 2 and 3 are not written. The builder runs one filter over the finished list (`drawlist::sensitive`), so an op an author or a package wrote is covered as well.
7. **`KEY_FX`** (version 3): uses the `press_t` of the `ANIM_KEY` in its scope. `scale = mix((1, 1), (scale_x, scale_y), press_t)` about the key centre, on the face only when `fx_flags` bit 0; legend colour `mix_srgb(legend, pressed_text, press_t)` when `pressed_text ≠ 0`; glow = `SHADOW_DROP`-style blur of the face shape in `glow_color` with `blur_radius = glow_radius * press_t`.
8. **`TIMELINE`** (version 3): age `a` = the trigger's age (§3.6). `once`: `a < 0` → every channel holds its first key; `0 ≤ a ≤ horizon_ms` → interpolate at `a`; `a > horizon_ms` → hold the last key (the list goes back to 0 Hz). `live`: interpolate at `fmod(clock_ms, period_ms)`. Between keys `i` and `i + 1`: `u = (t - t_i) / (t_{i+1} - t_i)`, `v = lerp(v_i, v_{i+1}, ease_i(u))`; tint uses `mix_srgb`; `catPose` and `imageFrame` hold `v_i`. Channels compose in the scope as `XFORM(translate(tx, ty) · rotate(rot) · scale(sx, sy))` about the centre the header's `origin` names (`0`: the scope's first op's centre; `1`: the newest `recent_hits` entry with `0 <= age_ms < 1000`, at `(norm_x * view_w, norm_y * view_h)`; `2`: that hit's x with the scope centre's y; `3`: the transform is `translate(hit + (tx, ty)) · rotate(rot) · scale(sx, sy) · translate(-scope centre)`, i.e. the scope's first op's centre lands on the hit and the channels act about it; no such hit → the scope's first op's centre), then `ALPHA(alpha)`, then tint (every fill in the scope becomes `mix_srgb(fill, tint.rgb, tint.a)`). `imageFrame k` shifts each `IMAGE` in the scope by `k` frames of size `(u1 - u0) × (v1 - v0)`, left to right then down.
9. **`REACT`** (version 3): a row fires when its event age is `0` (event rows) or when `idle_age` crosses `idle_q[when_arg] * 100 ms` (idle rows). A `trigger = 10` target's age is the age since its newest firing row fired. A cat-pose row holds its pose while `0 ≤ age < 1200 ms` (event rows) or while the pause lasts (idle rows); otherwise the theme's own pose.
10. **`TRANSITION`** (version 3): `p = ease(clamp(age / duration_ms, 0, 1))` with `age` = `appear_age_ms` / `dismiss_age_ms` / `mode_age_ms`; a dismiss plays `p' = 1 - p`. `fade`: alpha `p`. `slide`: translate `(dx, dy) * (1 - p)`. `scale`: `mix(0.92, 1, p)` about the view centre offset by `(dx, dy)`. `iris`: clip to a circle at the view centre offset by `(dx, dy)` with radius `p * hypot(view_w, view_h)`. `wipe`: clip to `x ≤ p * view_w` (`dx < 0`: from the right). The builder writes `style = fade` when `MKDBuildInput` has reduce motion.
11. **`EMITTER`** (version 3): particle `i` of `count` (`h_k = hash32(i * 4 + k) / 2^32`): burst triggers spawn all at the trigger (`age_i = trigger age`); `trigger = 0` spawns continuously (`age_i = fmod(clock_ms + i * life_ms / count, life_ms)`). Direction `θ = -π/2 + (h_0 - 0.5) * spread`, speed `speed * (0.6 + 0.4 * h_1)`, size `size * (0.7 + 0.6 * h_2)`, colour `palette[i % 4]`, alpha `1 - (age / life)^2`, gone at `age ≥ life`. Position `origin + v * age + 0.5 * g * age²` plus the kernel's term: `1 petal g = (0, 60)`, sway `6 * sin(age * 4 + i)`; `2 sparkle g = 0`, alpha `× (0.5 + 0.5 sin(age * 20 + i))`; `3 snow g = (0, 30)`, sway `4 * sin(age * 3 + i)`; `4 heart g = (0, -40)`; `5 star g = (0, 120)`, spin `age * 6`. Kernel 16 evaluates the author's GPU functions `pos(seed, age, hit) -> vec2` and `look(seed, age) -> vec4` from `shader_id`, with `seed = h_0`. The numbers above are the starting values; C5b freezes them with goldens before any version-3 list ships. `origin 0` without a hit inside 1000 ms falls back to the key centre (`key_filter`) or the view centre.

---

## 7. Built-in Procedural Shaders (`SHADER_DEF` `shader_kind` `1..5`)

When `shader_kind` is `1..5` (`code_len == 0`), all three replayers evaluate the same analytic procedural kernel over normalized `uv = (x/w, y/h)`, `t = clock_ms * 0.001 * (speed_q8 / 256.0)`, `k = intensity_q8 / 256.0`, `sc = scale_q8 / 256.0`, blended over the surface by `opacity_u8 / 255.0`:
- `1 liquidGlass`: caustic specular bands `0.5 + 0.5 * sin((uv.x * 5.2 + uv.y * 3.4) * sc + t * 1.4 + 0.6 * sin(uv.y * 6.0 * sc - t))` tinted by `accent_color`.
- `2 waterRipple`: concentric rings from `recent_hits` (`age < 1.0s`) + idle wave `sin(hypot(uv.x - 0.5, uv.y - 0.5) * 18.0 * sc - t * 2.6)`.
- `3 inkDiffusion`: multi-octave smooth value noise wash modulated by `accent_color` and `energy`.
- `4 filmRelief`: diagonal brushed sheen `(uv.x * 0.7 + uv.y * 0.7)` + subtle grain hash.
- `5 iridescentSilk`: phase-shifted RGB cosine interference `0.5 + 0.5 * cos(6.28318 * (sc * (uv.x * 0.8 + uv.y * 0.5) + 0.18 * sin(t + uv.y * 4.0) + (0.0, 0.33, 0.67)))` mixed with `accent_color`.
When `shader_kind == 16`, `utf8` carries the Mew shader source lowered to target (`MSL` / `AGSL` / `GLSL 300 es`).

---

## 8. Damage Regions (`LAYER_REGION 0x53` & `mkd_compute_damage`)

Each keyboard draw list emits up to 4 `LAYER_REGION` markers (`0 backdrop`, `1 candidate_bar`, `2 key_grid`, `3 overlay_fx`), each recording its logical bounding box `(x, y, w, h)` and 32-bit FNV-1a `content_hash`:
- Static idle frame (`prev == curr`, no active touches/springs, `region_flags & 1 == 0`): **0 dirty rects** (0 Hz redraw).
- Single key press/release: returns the union of affected keys' padded bounds (`pad = max(4 + blur*2, ripple_radius)`).
- Candidate text update: only region `1` (`candidate_bar`) is dirty; backdrop and key grid are untouched.

---

## 9. Additions after v1.0 (additive)

- **C ABI is implemented**: `meowpuut-ffi` feature `kdl` (12 `mkd_*` symbols). `MKDLayoutState` gained `uint16_t popup_key` (`0xFFFF` = none) + `uint8_t reserved[6]` **at the end** — rebuild your Swift/Kotlin mirrors. Return codes (all `int32_t` calls): `0` ok, `-1` bad arg/UTF-8/layout, `-2` Mew front end rejected script, `-3` unknown built-in, `-5` theme.json not an object, `-6` internal, `-7` capacity, `-10..-25` validator rule (order in `meowpuut.h`). `mkd_build_from_meow` takes built-in ids or `@meow 8.0`; `<=6.0` goes `mpl_import_theme` → `mkd_build_from_theme_json`.
- **Press balloon** (HOSTS §5.10 item 7): Core draws it in region 3 when `popup_key` is set; rebuild on touch down/up only. iOS `press_a_t0/t120` captures are *held* presses with the balloon.
- **字景 dither packing** (HOSTS §5.10 item 8): grid dots → `PIXEL_BITS` tiles; replayers must support `PIXEL_BITS` with ≤64×64 cells efficiently (hundreds per frame).
- `ANIM_KEY.release_ms = 90` from the builder. No `mkd_ref_atlas_r8`: the reference raster samples `MPGT` directly (glyphs missing from MPGT render empty → use the diff.py glyph mask).
- **Goldens**: `Tests/kdl-goldens/` — `index.json` lists each `<name>.mdl` + `<name>.png` (Rust reference raster, scale 3) + `<name>.frame.json` (the `MKDFrameState` to replay) + `ios_capture` (path of the iOS keyboard capture it was checked against; captures are not in this repo). 7 `m1_*` primitives (key plate, glass, enamel, pixel, deck gradient, label glyphs, candidate bar) + per built-in skin: `idle-light/dark`, `press_a_t0/t60/t120-light` (held, balloon), `release_a_t60-light`, `candidates-light`. `pixel_atlas_r8.bin` = `mkd_pixel_atlas_r8` output. Regenerate: `cargo run --release -p meowpuut-kdl --features png-export --example kdl_goldens -- <ios manifest.json> <out>`.
- **`CAT` (`0x0C`) canvas + art table (additive, payload unchanged)**: `size` is the canvas **height**; canvas width = `size × aspect`, `(cx, cy)` its centre; replayers stretch their art over it (pixel art nearest-neighbour). `cat_flags` bits 1..3 = style: `0` sculpted (`loaf`→`<cat>_edge_lounge` 112/72, `sit`→`<cat>_edge_rest` 72/80, else `<cat>_edge_peek` 1; 5..7 reserved = 0), `1` pixel (`pixel_<cat>`, 1), `2` classic (`classic_<cat>`, mimimo 0.9135 / momo 1.0543), `3` centenary (`loaf|sleep`→`doze`, `cheer`→`cheer`, else `idle`; 1), `4` tail (`classic_mimimo_tail`, 4.02; `who=1` draws nothing). Single implementation: `meowpuut_script::drawlist::cat_aspect` (+ `cat_flags`, `CAT_STYLE_*`, `CAT_POSE_*`). Square art = old semantics. Assets = iOS `Keyboard/Cats.xcassets`, `Keyboard/CentenaryCats.xcassets`, `MobileSkinArt.xcassets` (@3x).
- **Bar cats** (HOSTS §5.10 item 11): Core places them like iOS `BarFrame`/`CatArrangement` (fixed arrangement `mimimoLounge` = iOS `-catDay 1`). `perched` sculpted/classic: body as `PUSH CLIP(above glass edge) CAT POP`, then per paw `PUSH CLIP(paw outline) CAT POP` after every body (paws in front of the glass); pixel/centenary: one `CAT` each. `edges`: 米米莫 is parted at the glass's rect top on a whole point (`floor(bar_y)`): below it `PUSH CLIP CAT POP` in region 1 **before** the glass, above it `PUSH CLIP CAT POP` in region 3 ahead of the tail and 莫莫 (so a `belowPopup` overlay lies under his head as under every cat). A whole cat (a layout's seat, a free seat) wears the theme's art: auto/sculpted/sakura the sculpted `PEEK`, classic/pixel/centenary `SIT`, its seat the `cat_aspect` canvas. Replayers draw nothing extra. Reference raster: `RefCats::load(<…/iOS>)` in `RefAssets.cats`.

## 10. Golden Conformance Standard & Core Integration Updates

- **Authoritative Pixel Goldens (iOS Metal Replay)**:
  - **iOS is the pixel reference**: the canonical golden PNGs are the **iOS Metal GPU replays** of each `Tests/kdl-goldens/<name>.mdl` written to the iOS replay PNGs (kept with the iOS app, not in this repo) (rendered on Apple Metal with iOS's real SF Pro / SF Pro Rounded / SF Mono / PingFang TC fonts and cat assets), first verified against the fixed iOS keyboard captures under `diff.py` thresholds.
  - **Android GPU conformance**: Android AGSL (API 33+) and GLES 3.0 (API 26–32) GPU replays compare against the iOS replay PNGs (kept with the iOS app, not in this repo).
  - **Per-golden glyph masks & label bboxes**: alongside `<name>.mdl` and `<name>.frame.json` in `Tests/kdl-goldens/` (indexed in `index.json` under `glyph_mask` and `glyph_bboxes`), Core emits:
    1. `<name>.glyphmask.png` (`width × height` RGBA8, white `255` = system-font `TEXT` / `atlas_id=0` `GLYPH_RUN` / live-clock ink silhouette, black `0` elsewhere) for `diff.py`'s glyph-edge mask;
    2. `<name>.glyphs.json` (`[{kind, pixel_atlas, key_index, text, bbox_pt:[x,y,w,h], bbox_px:[x,y,w,h]}]`) so Android conformance can mask cross-OS SF Pro vs Roboto label boxes while holding every key plate, shadow, rim, gradient, icon, cat sprite, and `atlas_id=1` `pixel12` glyph to `SSIM >= 0.99`.
  - **Role of the Rust Reference Raster (`mkd_rasterize_rgba`, `Tests/kdl-goldens/<name>.png`)**: no longer the cross-platform pixel standard. Retained strictly for deterministic Core tests of structure/geometry/op-lists/colours and for offline CPU baking (static posters, widget bitmaps, Live Activity fallbacks) under looser tolerance — never for live keyboard rendering.
- **L2 Custom `@meow 8.0` Shaders (`SHADER_DEF 0x49`, `shader_kind = 16`)**:
  - `deckShader` (`shader_id = 2`) and `capShader` (`shader_id = 3`) lower via `meowpuut_script::shade` into Metal (`MSL`), Android `AGSL`, and `GLSL ES 3.00`, emitting **three `SHADER_DEF` ops under the same `shader_id`** with `op.flags` bits `0..1` naming the target (`0 = MSL`, `1 = AGSL`, `2 = GLSL ES 3.00`; built-in kinds `1..5` keep `flags == 0`) and `opacity_u8` carrying `@ N%`. Each GPU replayer accepts `flags` `0..=2` when `shader_kind == 16`, keeps its own target dialect, and shades `SHADE_RECT (0x48)` over the deck (`uv = [0,0,1,1]`) or per key (`uv = deckUV`, `key_color = rest_fill`).
  - **The clock is real time, at 1x.** A kind-16 shader's `time` (`mew_time` in every dialect; a host wrapper's `uTime`), `idleAge` and `transitionAge` are wall seconds at slope 1, and its `speed_q8` is always 256: the flash gate proves the shader at exactly that rate (`shader_proof`: the clock is a ramp of slope 1; `TV_LIMIT` 0.5, `RED_TV_LIMIT` 0.35 a second). A host must not scale this clock by anything: not a built-in shader's speed, not a theme.json `surface.shader.speed`, not a Studio speed slider. A shader's variation a second grows with the clock's rate, so a host that runs it k times faster has only k × the bound (at 1.4x a shader proven under 0.5 can reach the 0.7 that more than three flashes a second need). Built-in kinds `1..5` are proven at their op's own `speed_q8`, which a host runs as given and never above.
- **Squircle, `ANIM_KEY`, Builder & Cache Clarifications**:
  - **Squircle (`ShapeKind 2`)**: `p = 2.2` superellipse spanning `e = min(1.14 * r, min(hw, hh))` (§4).
  - **`ANIM_KEY` exact math & tint**: base sink in `anim.rs` is `(press_t > 0.5 ? sink_depth : sink_depth * press_t) + spring_sink`, clamped to `[-0.45 * sink_depth, 1.25 * sink_depth]`; fill tint `mix_srgb(rest_fill, pressed_fill, press_t)` replaces only fills equal to `rest_fill`.
  - **ABI & return codes**: `MKDKeyMetric.label_pt` (`u8`, 0 = Core role default 23 / 15 pt), `MKDCandidateItem.secondary` (`u8`), `MKDCandidateItem.label_pt` (`u8`, the host's candidate text size, 0 = Core's 20 pt; either is capped at 79 % of the cell height; Android JNI: layout byte 55 for every cell that is not status text), `MKDLayoutState` trailing `uint16_t popup_key; uint16_t reserved; float clock_ms;` (identical `sizeof(MKDLayoutState)` to the former `reserved[6]`), and `-8` (`BuildError::ThemeLine`). Core caches 4 baked `ThemeModel` entries so touch down/up rebuilds only the draw list.
  - **Pinyin readings and the expand key (2026-12-11, layout ABI revision 2)**: `MKDKeyMetric` gains `pinyin_hint` / `pinyin_hint_len` (offsets 80 / 88, size 80 → 96): the reading under a Zhuyin letter (or a Cangjie / Shuangpin reading). `hint` stays the swipe-tone mark or nine-key digits in the top-right corner. Core draws the reading as iOS `KeyCapView` does: a 9 pt system line (`min(9, 0.33 h)`, fit to the cap's width down to 75 %) whose line box ends 2 pt above the cap's foot, the letter at `min(21, 0.78 h, ⌊0.62 h⌋)` centred in the band above, the reading's ink at 90 % of the legend's (100 % in increased contrast). It breathes as iOS `updatePinyinHintMotion` does, with one `ANIM_AMBIENT` kind 3 per reading on the replayer's own clock (`amp = (1 − 0.65/0.9)/0.25`, `speed = π/6`, `phase = π/3`: 0.65/0.9 → 1 → back over 4 s, every reading on one phase); none under Reduce Motion, Increase Contrast, effects tier 0, or on a dimmed cap. `MKDLayoutState` gains `chevron_x` / `chevron_y` (offsets 104 / 108, size 104 → 112): the host's expand key centre, where the bar's chevron is drawn (LAYOUT.md §14.4). JNI: header 72 B (chevron `2 * f32` at 64..72), byte 54 bit1 = revision 2 (required), key headers 36 B with `u16 pinyin_hint_len` at 34 and the reading's bytes after `hint`.
  - **Still readings (2026-12-12, layout ABI revision 3)**: the readings follow the host's own keys. `MKDLayoutState` gains `uint8_t pinyin_breathes` (offset 112, size 112 → 120; anything but 0 or 1 fails the build): 1, the host's keys breathe them (iOS), and Core does as above; 0, the host draws them still (Android `KeysView`: 85 % of the legend's ink, all of it when opaque or in increased contrast), and Core draws them so, with no `ANIM_AMBIENT`, so a Core-drawn deck whose only motion was the breath no longer redraws every frame. JNI: header 76 B, `u8 pinyin_breathes` at 72 (0 or 1) and 73..76 reserved 0; byte 54 bit2 = revision 3 (required; revision 2's bit1 is refused).
- **Android `mkd_*` JNI (`crates/meowpuut-ffi/src/kdl_jni.rs`, feature `kdl`)**:
  - Exports `Java_com_krysta1ll_meowpuut_android_engine_NativeEngine_mkd{Validate,BuildFromMeow,BuildBuiltin,BuildFromThemeJson,EvalAnimKey,EvalAnimAmbient,ComputeDamage,PixelAtlasR8,LookupPixelGlyph}` over flat little-endian `ByteArray`/`FloatArray`/`IntArray` buffers (`layout`: 52 B header + UTF-8 preedit/keys/candidates; `frame`: 204 B `MKDFrameState`), throwing `IllegalArgumentException` with the exact `mkd_*` error code on any invalid input or rejected script (zero silent error swallowing).

## 11. 字景 Open Keys, Live Arrival Clock & Scene View Evaluator (additive)

- **New Mew words** (HOSTS §5.3, §5.10 item 13): `keycap legend: bits <1..6pt>` (open keys with hand-cut pixel legends, one `PIXEL_BITS` each, `halo_bits = 1` in the deck paper), `keycap space: cap | rule` (space bar as a rule with turned-up ends: plain `RECT`s), `keycap return: cap | plate` (return as a `stepped` accent plate with a paper rim), `surface seam: top <pt> bottom <pt>` (字景 paper thins into the host at both edges).
- **`PIXEL_BITS` usage & non-lossy dither tiling** (HOSTS §3.1): replayers must honour `halo_bits` (Chebyshev ≤ n cells, halo colour 0 = none) and `BLEND_MODE Clear` around `PIXEL_BITS` (the bottom seam clears 2 pt cells by the 4×4 Bayer threshold). Scene lowering routes through `meowpuut_glyph::Mdl1`, cutting pending 1 pt / 2 pt dither runs on cell overlap so translucent water/mist layers keep exact painting order.
- **字景 picture & live arrival clock** (`material: glyph`): engine paper/ink/vermilion → palette deck/key text/accent, other colours snapped to RGB555. When `MKDLayoutState.clock_ms == 0.0`, the list is the deterministic `t = 0` arrival frame (`prime(1)` + `arrive()`, `form = 0`, `near.clock_ms = 0`); for `clock_ms > 0.0`, arrival `form` progresses smoothly over `FORM = 7` ticks at `12 Hz` alongside `near.clock_ms` and world ticks. Near is under the keys at night and over them by day (legends cut out in paper). Built-in `glyph` palette: paper `#EFE6DE` / `#101010`, ink `#191919` / `#E6E6D6`, vermilion `#C54229` / `#DE5A3A` (iOS `GlyphPalette`).
- **Direct scene view evaluator**: `meowpuut_kdl::eval_view_to_mdl1(source, host_override, params, view_name, env)` evaluates `@meow 8.0` scene / Nyadeco `view` scripts (including `draw.field` across all 12 shipped + 10 web scenes at `env.clock_ms`) directly to validated `MDL1` bytes.
- **Open keys press**: `ANIM_KEY rest_fill = key text with alpha 0` → an ink `stepped` plate appears while held; the return plate goes accent → ink.

## 12. mdl1-residual-core (2026-12-04 — contract notes)

1. **System text is laid out by Core** (`meowpuut-kdl/src/system_text.rs`): every centred `TEXT` the builder writes in family 0 (system) or 1 (rounded) carries an explicit alphabetic baseline (`baseline = 0`) on UIKit's line box: SF only 0.952 / 0.2413 em; any codepoint of the zh-Hant cascade's `.PingFangUI…TC` (Han, kana, bopomofo, full-width forms, tone marks U+02CA/U+02CB, and U+02C9 under rounded) 1980 / 432 of 2048; U+02C9 under system → Helvetica Neue hhea + line gap. Replayers draw system-family fallback with the **system cascade** (`CTFontCreateForString(systemFont(size, weight), …)` / Android's system fallback), never `PingFangTC-<w>` by name, and do not re-centre an alphabetic baseline. Serif / mono / pixel keep `baseline = 1 (middle)`.
2. **`theme.json` typography** (`@meow <= 6.0` adapter): `fontFamily` (`mono`/`pixel` → mono), `fontWeight` (every key, accent included) and `keyScale` (role `character`) / `utilityScale` (other roles) apply to key legends, as iOS `KeyboardKeyTheme.legendFont`. Native picks the scale by `KeyboardKey.isCharacter` (text/engine action); hosts send role `character` for those keys under a UGC theme (the bottom-row `，。？` keys are `.utility` style with a text action).
3. **`ICON 0x80..0x83`** (shift, shift.fill, capslock.fill, delete.left) are the iOS keycap symbols at regular weight, point size = `size`: rounded centre-line polygons in `atlas.rs` (`SHIFT_ARROW` − 0.030, `DELETE_TAG` − 0.094, stroke `max(0.077, 1.2 / (size·scale))`), reaching up to ±0.54·size. Core is the one icon source: replayers port this, and the iOS replayer's `sfSymbolIcon` substitution for `0x80..0x89` goes.
4. **Built-in key shadows** follow iOS `KeyCapView` (offset 1 pt, `shadowRadius 0`, which Core Animation draws at 3x with a ~2 px edge ramp and ~1 px side spill, fitted as `blur 0.67 pt` = sigma 1 px): `current` / `centenary` lists carry `blur 0.67pt` (was 1 pt / default 1.5 pt); `centenary`'s rim is the uniform 1 pt stamp outline (`rim hairline`, `#A67C3D` 36 % / `#DFBD7A` 42 %) instead of the foil gradient; `current` drops the 7 % black key `edge` line (iOS draws that hairline on balloons only).

## 13. Mew v2 ABI (C0 freeze; declarations behind `MEOWPUUT_MEW_V2_DRAFT`)

Offsets are for the LP64 targets the apps ship (iOS arm64, Android arm64-v8a / x86_64); `tests/mew_v2_abi.rs` compiles `tests/mew_v2_abi.c` against `meowpuut.h` and `_Static_assert`s every offset below. Every struct that grows carries `struct_size` first; Core accepts only sizes it knows (`MKD_E_STRUCT_SIZE` otherwise). Both apps assert `mkd_abi_version() == MKD_ABI_VERSION` at start-up; Core tags first, both apps bump the pin the same day.

### 13.1 `MKDEnv` (12 B; host-quantized, never raw)

| Offset | Type | Field | Values |
| --- | --- | --- | --- |
| 0 | `u8` | `daypart` | 0 unknown, 1 dawn, 2 day, 3 dusk, 4 night |
| 1 | `u8` | `season` | 0 unknown, 1 spring, 2 summer, 3 autumn, 4 winter |
| 2 | `u8` | `weather` | 0 unknown, 1 clear, 2 cloudy, 3 rain, 4 snow, 5 storm, 6 fog, 7 wind (older than 6 h → 0) |
| 3 | `u8` | `temp` | 0 unknown, 1 cold, 2 mild, 3 hot |
| 4 | `u8` | `battery` | 0 unknown, 1 ≤ 20 %, 2 ≤ 50 %, 3 ≤ 80 %, 4 > 80 % |
| 5 | `u8` | `power` | bit0 charging, bit1 low power mode |
| 6 | `u8` | `festival` | 0 none, else `KeyboardFestival` index + 1 |
| 7 | `u8` | `mode` | 0 letters, 1 zhuyin, 2 keypad, 3 symbols, 4 numpad |
| 8 | `u8` | `field_kind` | 0 default, 1 search, 2 email, 3 url, 4 number |
| 9 | `u8` | `known` | bit0 `power`, bit1 `mode`, bit2 `field_kind` were supplied (`MKD_ENV_KNOWN_POWER/MODE/FIELD`). Their value 0 is a real value, so an axis whose bit is clear is unknown and matches no `env` pick. Bits 3–7 must be 0; Core ignores them, no error |
| 10 | `u8[2]` | `reserved` | 0 |

### 13.2 `MKDBuildInput` (96 B) — `mkd_build_thm(h, in, out)`

Carries **no geometry**: geometry comes only from the cached `MLY1`/`MLC1` named by the ids (LAYOUT.md). It replaces `MKDLayoutState` for THM builds.

| Offset | Type | Field | Meaning |
| --- | --- | --- | --- |
| 0 | `u32` | `struct_size` | 96 |
| 4 | `u32` | `flags` | bit0 dark, bit1 high contrast, bit2 reduce motion, bit3 reduce transparency, bit4 sensitive field (base list: no `REACT`, no hit particles), bit5 chevron enabled |
| 8 | `u64` | `layout_id` | from `mkd_layout_resolve` |
| 16 | `u64` | `cells_id` | from `mkd_layout_cells`; 0 = idle row |
| 24 | `MKDEnv` | `env` | §13.1 |
| 36 | `f32` | `scroll` | candidate scroll along `MLC1.scroll_axis` |
| 40 | `f32` | `clock_ms` | 字景 only (`HINT.field_clock_hz > 0`); else must be 0 |
| 44 | `u16` | `popup_key` | slot whose press balloon shows; `0xFFFF` none |
| 46 | `u8` | `palette_index` | 0..5 |
| 47 | `u8` | `effects_tier` | 0..2 |
| 48 | `u8` | `glass_shape_override` | 0..3 |
| 49 | `u8` | `glyph_scene` | 0..12 |
| 50 | `u8` | `replay_max_version` | Studio preview only (LAYOUT.md §11): `0` = what this Core writes; `1..5` = draw what a replayer capped at that MDL1 version shows (the list if it fits, else the `MODL` static snapshot, else the built-in default). The extension writes 0 |
| 51 | `u8` | `studio_flags` | Studio preview only: bit0 no full access (sounds fall back to the system click; host-only data absent). The extension writes 0 |
| 52 | `u32` | `reserved1` | 0 |
| 56 | `i64` | `glyph_distance` | 字景 journey distance |
| 64 | `const MKDKeyFace *` | `faces` | one per `MLI1` slot, same order |
| 72 | `size_t` | `face_count` | = `MLI1.slot_count` |
| 80 | `const MKDCellText *` | `cell_texts` | one per `MLC1` cell, same order (host-ellipsized display strings) |
| 88 | `size_t` | `cell_text_count` | = `MLC1.cell_count` (0 with `cells_id = 0`) |

`MKDKeyFace` (40 B): `0 text`, `8 text_len`, `16 hint`, `24 hint_len`, `32 u8 icon_id` (0 or `0x80..0x89`), `33 u8 flags` (bit0 menu dot, bit1 dimmed), `34 u8 label_pt` (0 = role default), `35 u8 reserved`, `36 u32 reserved`. `MKDCellText` (16 B): `0 text`, `8 text_len`.

### 13.3 `MKDFrameState2` (248 B)

| Offset | Type | Field | Meaning |
| --- | --- | --- | --- |
| 0 | `u32` | `struct_size` | 248 |
| 4 | `f32` | `clock_ms` | as `MKDFrameState` |
| 8 | `f32` | `energy` | |
| 12 | `f32` | `wpm` | |
| 16 | `u32` | `combo` | |
| 20 | `u32` | `tap_count` | |
| 24 | `f32` | `return_age_ms` | Trigger 5; `< 0` none |
| 28 | `f32` | `space_age_ms` | Trigger 4 |
| 32 | `f32` | `key_age_ms` | Trigger 2 (any key) |
| 36 | `f32` | `letter_age_ms` | Trigger 3 |
| 40 | `f32` | `delete_age_ms` | Trigger 6 |
| 44 | `f32` | `pick_age_ms` | Trigger 7 |
| 48 | `f32` | `mode_age_ms` | Trigger 8 |
| 52 | `f32` | `appear_age_ms` | Trigger 1 |
| 56 | `f32` | `dismiss_age_ms` | `< 0` = not dismissing |
| 60 | `MKDEnv` | `env` | must equal the `MKDBuildInput.env` of the list being replayed |
| 72 | `MKDTouchSlot[4]` | `touches` | as `MKDFrameState` |
| 120 | `MKDHitEvent[8]` | `recent_hits` | as `MKDFrameState`; entries older than 1000 ms are scrubbed |

Derived, never stored: `idle_age_ms = key_age_ms < 0 ? appear_age_ms : key_age_ms`; the `idleAge` uniform/bind is `min(10 000, floor(idle_age_ms / 250) * 250)`. `transitionAge` = the age of the newest transition still within its `duration_ms` (appear, mode, or dismiss), else `1e6`.

`MKDEvalTransform2` (40 B): `0 u32 struct_size`, `4 dx`, `8 dy`, `12 scale_x`, `16 scale_y`, `20 rotation_rad`, `24 alpha_mul`, `28 u32 fill_color`, `32 press_t`, `36 hue_shift_rad`.

New entry points (each mirrors the v1 call it supersedes): `mkd_eval_anim_key2`, `mkd_eval_anim_ambient2`, `mkd_compute_damage2`, `mkd_rasterize_rgba2`. The v1 calls stay until X. One implementation each in `anim.rs`; `Mdl1Animation.swift`, `MdlAnimation.kt` and the shader uniforms port it.

### 13.4 Layout and THM calls

`mkd_build_thm_studio` (main app and site only: the same list as `mkd_build_thm` plus the §13.5 part map), `mkd_thm_compile`, `mkd_thm_verify`, `mkd_thm_open`, `mkd_thm_close`, `mkd_thm_section`, `mkd_layout_resolve`, `mkd_layout_cells`, `mkd_layout_hit`, `mkd_layout_cell_at`, `mkd_build_thm`, `mkd_abi_version` — signatures and return codes in `meowpuut.h`; formats in LAYOUT.md §3 and THM.md. Memory goes back only through `mkd_release_bakes` (no `mkd_trim`).

New return codes: `-26` MDL1 unknown opcode (implemented); draft: `-30 MKD_E_STALE_ID` (layout/cells id evicted: resolve again), `-31 MKD_E_THM_FORMAT`, `-32 MKD_E_THM_VERSION`, `-33 MKD_E_STRUCT_SIZE`, `-34 MKD_E_LAYOUT_INPUT` (`MLI1`/`MLC1` malformed). `-27..-29` are kept for further validator rules.

### 13.5 `MPM1` part map (studio only; never in the replay stream)

`mkd_build_thm_studio` returns it next to the MDL1 list it describes. The extension never loads it. The studio uses it for `studio_pick` on parts that are not keys or cells, for cost per layer, and as the `(kind, index)` key into source spans (LAYOUT.md §11).

Header 24 B:

| Offset | Type | Field | Meaning |
| --- | --- | --- | --- |
| 0 | `u8[4]` | `magic` | `"MPM1"` |
| 4 | `u16` | `version` | `1` |
| 6 | `u16` | `header_size` | `24` |
| 8 | `u32` | `byte_len` | 24 + 16 × `entry_count` |
| 12 | `u16` | `entry_count` | |
| 14 | `u16` | `entry_size` | `16` |
| 16 | `u32` | `op_count` | must equal the MDL1 header's `op_count` |
| 20 | `u32` | `reserved` | 0 |

Entry 16 B, sorted by `op_first`; the entries tile `[0, op_count)` exactly (every op belongs to one part, so costs add up):

| Offset | Type | Field | Meaning |
| --- | --- | --- | --- |
| 0 | `u32` | `op_first` | first op index |
| 4 | `u32` | `op_count` | ≥ 1 |
| 8 | `u8` | `kind` | `0` key, `1` cell, `2` chevron, `3` idle item, `4` cat, `5` deck, `6` bar, `7` balloon, `8` long-press menu, `9` author layer (a Mew view or shader layer), `10` emitter, `11` transition |
| 9 | `u8` | `layer` | cost layer: `0` deck, `1` keys, `2` bar and cells, `3` cats, `4` overlays (balloon, menu, transition), `5` effects (emitters, particles, timelines), `6` author layers |
| 10 | `u16` | `index` | key: `MLI1` slot; cell: `MLC1` result cell; idle: 0..3; cat: 0..1; author layer / emitter: declaration ordinal in the source; else 0 |
| 12 | `u16` | `z` | draw order (keys: `MLY1.z`; others: their stacking rank) |
| 14 | `u8` | `role` | keys: `MLI1` slot `role`; else `0xFF` |
| 15 | `u8` | `class` | keys: `MLI1` slot `class`; else `0xFF` |

A part can own several separate op runs (a key's face and its later `KEY_FX` glow); each run is its own entry with the same `(kind, index)`.
