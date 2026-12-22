# meowpuut-script

The front end of 喵嗚 / Mew, the language of `@meow 8.0`: the Rust part of milestone L1 of [`docs/mew/LANGUAGE.md`](../../docs/mew/LANGUAGE.md) (§19). It reads a script, routes it by version, parses, normalises, formats, checks (types, effects, tiers, capabilities, static budgets), folds the bake-time constants and expands slots and generators into the `@meow 6.0` text the legacy theme parser reads.

Everything is a pure function from text to a tree or diagnostics: no panics on any input, no clock, no files, no environment, deterministic output, `#![forbid(unsafe_code)]`, no default dependencies. `DESIGN.md` is the map of the modules; `SPEC_NOTES.md` records every reading of an ambiguous specification.

## Using it

```rust
use meowpuut_script::{check, expand, format, ParamOverrides, ParamValue};

let source = "@meow 8.0\nparams { hue: num = 0.5 in 0..1 }\nlet paper = hsl(hue, 0.28, 0.92)\n\
              palette light {\n  deck: ${paper} -> ${shade(paper, -0.06)} @ 180deg\n}\n";

// Diagnostics in the repair-prompt format of LANGUAGE.md §12.1.
let report = check(source, None);              // or Some("keyboard.canvas")
print!("{}", report.render(source));
assert!(!report.has_errors());

// The canonical text (§13): what is exported and hashed.
let canonical = format(source).unwrap().value;

// One bake: params (overrides clamped to range and step), lets, slots,
// generators; legacy text for `parse_meow_script_to_json`.
let params = ParamOverrides { values: vec![("hue".into(), ParamValue::Num(0.3))] };
let baked = expand(source, None, &params).unwrap();
print!("{}", baked.report.render(source));       // notes and warnings survive success
println!("{}", baked.value.text);                     // "@meow 6.0\n\npalette light {\n  deck: #… -> #… @ 180deg\n}\n"
```

The entry points are `parse`, `format`, `check`, `fold`, `expand`, `compile` and `sample_contrast` (`src/lib.rs`). The report records any errors encountered and `Report::reached` says how far it got (`None`, `Routed`, `Parsed`, `Checked`, `Folded`, `Expanded`). `Err` carries the full report, and so does `Ok`: `format`, `fold` and `expand` return `Output { value, report }`, so the `N-NRM` repairs and the warnings of a successful run are not lost. `compile(source, host, &params)` runs the front end once and returns the report, the canonical text and the expansion together (what the WASM wrapper uses).

Stack contract (LANGUAGE.md §3.4): the pipeline does not depend on the caller's stack size. Every recursive walk is depth-bounded; bake-time evaluation counts expressions, blocks and calls together against `limits::EVAL_DEPTH` (160), statically in `bound` and again in `fold`, and an over-deep program is `E-LIM-003`. The deepest accepted programs run every entry point on a 256 KiB thread (`tests/stack_budget.rs`; they fit in 160 KiB in the test and release profiles). An unoptimised build (opt-level 0) needs up to 512 KiB. The stage functions (`check::analyze`, `bound::analyze`, `fold::constants_with`, `expand::expand_with`) are public for callers that need the typed program or a different budget (`fold::Budget`).

A file without a version, or below 7.0, is routed to the legacy path and not parsed here (§2.2); `7.x` is `E-VER-003`.

### `mew-check`

```sh
cargo run -p meowpuut-script --example mew-check -- [--host <id>] [--expand] <file | ->
```

Prints the diagnostics, then one line `route; host; tier; capabilities; reached`; a file that checks is also folded and expanded, so bake-time errors appear; `--expand` prints the expanded text. Exit status 0 (no error), 1 (errors), 2 (usage or I/O).

### Tests

```sh
cargo test -p meowpuut-script --locked
cargo clippy -p meowpuut-script --all-targets --locked -- -D warnings
# The expanded text through the real legacy parser (§2.3 C7, §18 test 2 for §4.1):
cargo test -p meowpuut-script --features legacy-differential --test s4_legacy
```

## Status after fix pass 2

The Rust front end implements version routing, parsing, normalisation, canonical formatting, static checking and bounds, and T0/T1 theme folding and expansion. The WASM wrapper and the documentation generator use the same compiler. A successful check exposes slider metadata in `Report::checked`. `Report::to_json(source)` includes stable diagnostic codes, byte spans, one-based scalar and UTF-16 columns, and the count of suppressed diagnostics.

For a slider change, `expand` bakes its current value. On release or import, call `sample_contrast(source, host, rules)`. The caller supplies a function taking a sample and its expanded theme and returning `Result<(), String>`. The sampler varies one parameter at a time under a shared 4,000,000-fuel budget. Its report carries `W-CON-001` for a rejected sample or incomplete coverage. The legacy theme parser, schema validator, contrast policy and product word lists belong to the embedding application.

The 48 pure builtins share a signature, cost and evaluator dispatch table. `fold::math::log` follows the pinned FreeBSD implementation. The differential tool and upstream revision are in [THIRD_PARTY.md](THIRD_PARTY.md). Large trigonometric arguments use approximate reduction. `tan`, `atan2` and `pow` have Mew-specific implementations.

The slot table covers supported positions in palettes, surface, keycap, motifs, layers and rigs. An unsupported position, including slots in effects, layout and type, gives `E-SLT-001`. The legacy differential suite covers supported examples and positions. Coverage of all shipped themes and device-level §18 conformance remains unmeasured.

The shader checker implements GPU eligibility, taint and per-pixel bounds. A legacy C shader under an 8.x header gives `E-SHD-008` through L1 (LANGUAGE.md §10.6). L2 supplies the C parser and shader emitters. L3a supplies view execution, kit resolution, formatted-text rendering and draw lists. The bytecode VM, native FFI, packages, Studio UI and LLM evaluation fall outside this crate. This worktree establishes no product release or full L1 milestone exit.
