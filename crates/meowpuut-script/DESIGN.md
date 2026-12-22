# Mew front-end design

This is the Rust implementation of the front-end portion of LANGUAGE.md §19 L1. The normative grammar and semantics live in [`docs/mew/`](../../docs/mew/). [SPEC_NOTES.md](SPEC_NOTES.md) records the readings this crate takes where the spec leaves a choice.

## Modules and dependencies

| Module | Responsibilities and consumers |
| --- | --- |
| `span`, `limits`, `diag` | Byte ranges into the original input, line indexes, ceilings, stable codes with explicit severity, bounded reporting and repair hints. |
| `lex`, `ast` | Program tokens, declaration lines and sprite rows. The AST uses token units, colours and sprite sizes. The line and slot lexers use AST block names and slot suffixes. |
| `route`, `norm`, `parse` | Extract the original script range, classify the header, apply token and parser repairs, build the tree. The parser reads cart and kit values once. It consults host signatures for named-argument repair hints. |
| `fmt` | Print the parsed tree in canonical order. It uses raw source for legacy lines and stored entry spellings for cart and kit. The pipeline supplies inferred `needs` after a successful check. |
| `host`, `ty`, `check` | Ten host profiles, grant matrix, kit and host signatures, type layouts, names, effects, placement, bounds on loops, GPU eligibility, taint and tier inference. |
| `bound` | Worst-case fuel, draw ops, state/save slots, shader limits and bake nesting. Owns `Bound` and `EntryBounds`, re-exported by `report`. |
| `fold`, `expand` | Metered evaluation of pure functions and constants, slot substitution, generator expansion, shader-use bindings and contrast sampling with the caller's validator. |
| `report`, `json`, `lib.rs` | Parsed tree and checked summary, diagnostic rendering, shared JSON and the public pipeline. The report uses AST, host, routing, diagnostics, bound and parameter value types. |

### Pipeline

1. `route::classify` selects the path. A missing version or version below 7 routes to the legacy host. The withdrawn 7.x draft gives `E-VER-003`. An 8.x script enters the new parser. For 9.0 and above, legacy-only content can route to the old reader with a warning. An 8.x construct in future-version content requires an upgrade.
2. The item scanner chooses the lexical layer and the point where trailing chat begins. Token rewrites preserve original spans. The parser assigns dense expression and loop IDs and validates block-head percentages. Domain checks that depend on the host run during checking.
3. The checker resolves declarations, types and cart defaults. It checks bodies, propagates effects and list writes through an acyclic call graph, enforces host grants and checks strings and identifiers. A caller can inject the product word list via `check::analyze_with`. The checker retains loop bounds by `LoopId` and typed and resolved operands by `ExprId`. An untouched operand has `None`; a unit-valued expression has `Some(Type::Unit)`; a checked expression with no binding has `Some(Res::None)`.
4. Static bounds use the same node fees as the evaluator. One table in `check::sig::stdlib` defines each builtin's signature, rate, GPU eligibility and operation. The folder matches the operation exhaustively. Top-level let intervals are memoised in dependency order. State initialisers contribute to the start budget.
5. The evaluator folds parameters and lets, then expands declaration slots and generators. A bake has 2,000,000 fuel and meters stored values against 1 MiB. `scheme` retains both colours through pure colour operations. A single-colour slot rejects a pair, and an integer slot rejects a fractional value. The legacy text starts with `@meow 6.0` and retains the base. Bound shader functions appear in `Expanded::shaders`.
6. For BakeTheme, `sample_contrast` repeats metered bakes with one axis changed per sample. It supplies each expansion to the caller's contrast rules. Sampling has 4,000,000 fuel and at most 96 bakes. It reports prevented coverage and failed samples with `W-CON-001`. Slider motion uses an ordinary single bake.

### Public contracts

| Entry point | Result |
| --- | --- |
| `parse` | Routing, diagnostics and the tree when the N-path parse succeeds. |
| `check` | `Report` with `checked: Option<CheckedSummary>`. The summary groups tier, grants used, canonical needs, state/save slots, entry bounds and parameter metadata. |
| `format` | Canonical source and report. A parsed file can format while carrying checker errors. |
| `fold`, `expand` | Folded constants or expanded theme, with the report on success and failure. |
| `compile` | One parse/check pass for the report, canonical source and expansion, consumed by the CLI and WASM wrapper. |
| `sample_contrast` | Sampling counts, fuel consumed and report. `rules` judges each expanded theme and supplies the reason for a failure. |

Errors and warnings share ten display slots. Normaliser records have 32 slots. `Report::dropped` counts overflow and is available in rendered reports and JSON. Diagnostic spans refer to the unmodified input. Columns are one-based in both Unicode scalars and UTF-16 units. `Code::as_str()` and the keys of `Report::to_json` form the wire contract. The browser wrapper preserves its playground fields and adds the core report as a JSON object.

### Limits and compatibility

- LANGUAGE.md §3.4 sets a combined bake depth of 160 across expressions, blocks and user calls. Both static and dynamic guards give `E-LIM-003`. The release stack regression runs on a 256 KiB thread. Earlier measurements put unoptimised stack use at up to 512 KiB.
- The static checker relies on structural limits for allocation. The evaluator meters held parameter, let and local value slots. Temporary allocations and all compiler heap allocations do not have a separate byte-accurate global meter. See notes 79 and 96.
- The slot table recognises verified positions in six legacy block families. Ordinary literal lines pass through to the legacy parser. Slots in `layout`, `effects`, `type` and unclassified positions receive `E-SLT-001`. The optional `legacy-differential` feature calls the Core legacy parser in tests. The embedding host runs the legacy schema, colour rules and final safety checks.
- The deterministic math kernels and the exact C reference are documented in [THIRD_PARTY.md](THIRD_PARTY.md). Beyond the medium reduction range the trigonometric functions lose accuracy. Mew specifies its own constructions for `tan`, `atan2` and `pow`.
- `fmt` templates are checked on text and restricted hosts and fold to template/argument values. Rendering them belongs to the draw-list implementation. Host time, input and handlers are checked statically.
- The C-style shader front end and the C-body case of the shipped-template header swap move to L2 (LANGUAGE.md §10.6). Golden JSON equivalence across every shipped theme and golden equality across CPU targets have not been established. Budget constants are specification values awaiting device measurements.

### Milestone handoff

| Milestone | Available here | Work still required |
| --- | --- | --- |
| L2 shaders | Checked Rust tree, typed functions, shader bindings, taint, GPU and per-pixel limits, deterministic math | C-to-AST parser, C4a import gate, first LEGACY emitter, later MSL/AGSL and shader host inputs, CPU fallback and real shader corpus tests. |
| L3a views | Checked view bodies, host signatures and kit roles, parameter metadata, entry bounds, unrendered text | Execute views with snapshots and resolved kits, emit and validate MDL1, replay on Rust/Swift/Kotlin, implement widget baking, scheduling, packages and output rules. |
| L4a VM | Cost table, node rates, value semantics and static analysis | Owned Program and borrowed views, bytecode/debug map, verifier, runtime and transactions. The current Checked borrows its File and source. |

The browser wrapper is a front-end interface. The site generator checks documentation fences against it. Installed product hosts, Studio integration, native FFI, MPT3 packaging, LLM evaluation and L0 convergence have separate owners. The measured corpus is in [tests/corpus/RESULTS.md](tests/corpus/RESULTS.md).
