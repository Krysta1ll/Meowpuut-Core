# Built-in keyboard skins (`@meow 8.0`)

Each built-in skin is a plain `@meow 8.0 for keyboard.theme` script. `meowpuut-kdl` embeds these files
(`crates/meowpuut-kdl/src/builtins.rs`) and builds them through `meowpuut_script::bake_theme_for_kdl` → MDL1,
the same path as a user or AI script. A built-in gets nothing a user script does not: the same source pasted
into the importer gives the same MDL1 bytes (`crates/meowpuut-kdl/tests/builtin_skins.rs`).

| id | file | parameters |
| --- | --- | --- |
| `current` | `current.meow` | `palette` |
| `classic` | `classic.meow` | `palette` |
| `pixel` | `pixel.meow` | `palette` |
| `centenary` | `centenary.meow` | — |
| `glyph` | `glyph.meow` | — (`glyphScene: auto` follows the 字景 journey) |

`palette` is `"rose" | "ocean" | "sage" | "lavender" | "amber" | "graphite"`, default `"rose"`. The host
fills it from the 候選配色 setting (`MKDLayoutState.palette_index` 0–5, same order).

Keep every file in the canonical form `meowpuut_script::format` prints; the test checks it.
