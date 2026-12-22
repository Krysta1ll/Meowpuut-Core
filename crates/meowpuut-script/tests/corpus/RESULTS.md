# Corpus results

Run on 2026-12-05 with `cargo test -p meowpuut-script --test corpus -- --nocapture`. The `docs/` and `legacy/` files were rebuilt with `python3 -I tests/tools/extract_corpus.py --groups docs,legacy` (a no-op rerun); the `site/` files come from the documentation website and are kept as extracted. Source hashes are in `SOURCES`.

## Totals

| Group | Kind | Cases | Pass | Fail (allow-listed) |
| --- | --- | ---: | ---: | ---: |
| `docs/` (`docs/mew/*.md` and hand-kept cases) | valid | 26 | 26 | 0 |
| `docs/` | fragment | 5 | 5 (determinism only) | 0 |
| `site/` (website `content/docs/mew/*.md`) | valid | 27 | 27 | 0 |
| `site/` | error (`fail=`) | 44 | 44 | 0 |
| `legacy/` (skin crate samples) | legacy | 3 | 3 | 0 |
| `legacy/*-as8` (header swapped) | valid | 1 | 1 | 0 |
| `legacy/*-as8` | expected error | 2 | 2 | 0 |
| **All** | | **108** | **108** | **0** |

No case was skipped and no allow-list entry is used.

What "pass" means (`tests/corpus.rs`):

- **valid**: `check()` reaches `Checked` with no error; the warning codes equal the case's `warn:` set (empty unless stated); `format()` succeeds, `format(format(x)) == format(x)`, and the formatted text checks with no error.
- **error**: docs: the stated code is among the errors. site: the stated code is the *only* error code (the `fail=` fence promises exactly that code).
- **legacy**: route is `Legacy(_)`, no error, `parse()` gives no tree and `format()` refuses it.
- **fragment**: `check()` twice renders identically (no panic, deterministic). Nothing else can be asserted of a non-file.

## Judgements

### Fixed since the last run

`docs/HOSTS-06` (HOSTS.md §10.9) and `docs/HOSTS-09` (§13.8) used a numeric literal where a kit token exists (`W-KIT-002`). The specification now uses `kit.stroke`; both cases pass with no warning.

`docs/LANGUAGE-05` (LANGUAGE.md §9.5, `E-TIR-004`, `E-TIR-002`, `W-KIT-002`): the `asset.image` example now uses `view small { }` and `kit.ink`, and left `ALLOWLIST`.

## Things to know

- **No deliberate error example in the specification is a ```meow fence.** The error examples of LANGUAGE.md, HOSTS.md, CANVAS.md and AI_PROMPTS.md are in ```text or untagged fences, which the extractor does not read.
- **Seven docs blocks are quoted inside ````text prompt templates** (AI_PROMPTS-01…07). By CommonMark they are template text, not fences; they are extracted anyway because they are what a model is shown as a correct answer.
- **Hand-kept docs cases**: `README-01`, `OUTFITS-01` and `PET_OUTFIT-01` do not start with a specification file name, so `extract_corpus.py` leaves them alone. `OUTFITS-01` and `PET_OUTFIT-01` are read by `tests/outfit.rs`.
- **Legacy group**: `ugc_safety-01` is the ```meow fence inside `AI_THEME_PROMPT_TEMPLATE` (`@meow 6.0`); `ugc_theme-01` is the lenient model sample (`@meow 5.0`); `ugc_theme-02` is the "flappy" stage sample (a withdrawn 7.0 draft block, so its header swap is `E-SYN-004`).
- Line numbers in `source:` are the line of the opening fence (docs, site, ugc_safety) or of the `r#"` that starts the raw string (ugc_theme).

## Per-case list

| Case | Source | Kind | Code / warning |
| --- | --- | --- | --- |
| `docs/AI_PROMPTS-01` | docs/mew/AI_PROMPTS.md:280 | valid |  |
| `docs/AI_PROMPTS-02` | docs/mew/AI_PROMPTS.md:434 | valid |  |
| `docs/AI_PROMPTS-03` | docs/mew/AI_PROMPTS.md:607 | valid |  |
| `docs/AI_PROMPTS-04` | docs/mew/AI_PROMPTS.md:959 | valid |  |
| `docs/AI_PROMPTS-05` | docs/mew/AI_PROMPTS.md:1052 | fragment |  |
| `docs/AI_PROMPTS-06` | docs/mew/AI_PROMPTS.md:1116 | fragment |  |
| `docs/AI_PROMPTS-07` | docs/mew/AI_PROMPTS.md:1152 | fragment |  |
| `docs/CANVAS-01` | docs/mew/CANVAS.md:380 | fragment |  |
| `docs/CANVAS-02` | docs/mew/CANVAS.md:818 | fragment |  |
| `docs/CANVAS-03` | docs/mew/CANVAS.md:1056 | valid |  |
| `docs/CANVAS-04` | docs/mew/CANVAS.md:1289 | valid |  |
| `docs/CANVAS-05` | docs/mew/CANVAS.md:1410 | valid |  |
| `docs/HOSTS-01` | docs/mew/HOSTS.md:663 | valid |  |
| `docs/HOSTS-02` | docs/mew/HOSTS.md:820 | valid |  |
| `docs/HOSTS-03` | docs/mew/HOSTS.md:974 | valid |  |
| `docs/HOSTS-04` | docs/mew/HOSTS.md:1240 | valid |  |
| `docs/HOSTS-05` | docs/mew/HOSTS.md:1433 | valid |  |
| `docs/HOSTS-06` | docs/mew/HOSTS.md:1568 | valid |  |
| `docs/HOSTS-07` | docs/mew/HOSTS.md:1680 | valid |  |
| `docs/HOSTS-08` | docs/mew/HOSTS.md:1797 | valid |  |
| `docs/HOSTS-09` | docs/mew/HOSTS.md:1924 | valid |  |
| `docs/HOSTS-10` | docs/mew/HOSTS.md:2063 | valid |  |
| `docs/HOSTS-11` | docs/mew/HOSTS.md:2165 | valid |  |
| `docs/LANGUAGE-01` | docs/mew/LANGUAGE.md:325 | valid |  |
| `docs/LANGUAGE-02` | docs/mew/LANGUAGE.md:348 | valid |  |
| `docs/LANGUAGE-03` | docs/mew/LANGUAGE.md:397 | valid |  |
| `docs/LANGUAGE-04` | docs/mew/LANGUAGE.md:427 | valid |  |
| `docs/LANGUAGE-05` | docs/mew/LANGUAGE.md:969 | valid |  |
| `docs/OUTFITS-01` | hand-written rain cape pattern (tests/outfit.rs) | valid |  |
| `docs/PET_OUTFIT-01` | kept by hand (the striped sweater of the outfit specification §2.10, not yet in docs/mew) | valid |  |
| `docs/README-01` | kept by hand (the minimal canvas sample of the introduction) | valid |  |
| `site/diagnostics-01` | Meowpuut-Universe/content/docs/mew/diagnostics.md:63 | error | E-VER-003 |
| `site/diagnostics-02` | Meowpuut-Universe/content/docs/mew/diagnostics.md:76 | error | E-HST-001 |
| `site/diagnostics-03` | Meowpuut-Universe/content/docs/mew/diagnostics.md:90 | error | E-LEX-001 |
| `site/diagnostics-04` | Meowpuut-Universe/content/docs/mew/diagnostics.md:106 | error | E-LEX-004 |
| `site/diagnostics-05` | Meowpuut-Universe/content/docs/mew/diagnostics.md:120 | error | E-SYN-002 |
| `site/diagnostics-06` | Meowpuut-Universe/content/docs/mew/diagnostics.md:133 | error | E-SYN-004 |
| `site/diagnostics-07` | Meowpuut-Universe/content/docs/mew/diagnostics.md:150 | error | E-SYN-007 |
| `site/diagnostics-08` | Meowpuut-Universe/content/docs/mew/diagnostics.md:171 | error | E-NAM-001 |
| `site/diagnostics-09` | Meowpuut-Universe/content/docs/mew/diagnostics.md:196 | error | E-NAM-003 |
| `site/diagnostics-10` | Meowpuut-Universe/content/docs/mew/diagnostics.md:213 | error | E-NAM-004 |
| `site/diagnostics-11` | Meowpuut-Universe/content/docs/mew/diagnostics.md:235 | error | E-NAM-005 |
| `site/diagnostics-12` | Meowpuut-Universe/content/docs/mew/diagnostics.md:251 | error | E-TYP-003 |
| `site/diagnostics-13` | Meowpuut-Universe/content/docs/mew/diagnostics.md:273 | error | E-TYP-006 |
| `site/diagnostics-14` | Meowpuut-Universe/content/docs/mew/diagnostics.md:288 | error | E-TYP-007 |
| `site/diagnostics-15` | Meowpuut-Universe/content/docs/mew/diagnostics.md:302 | error | E-TYP-009 |
| `site/diagnostics-16` | Meowpuut-Universe/content/docs/mew/diagnostics.md:316 | error | E-MUT-002 |
| `site/diagnostics-17` | Meowpuut-Universe/content/docs/mew/diagnostics.md:341 | error | E-MUT-004 |
| `site/diagnostics-18` | Meowpuut-Universe/content/docs/mew/diagnostics.md:367 | error | E-EFF-001 |
| `site/diagnostics-19` | Meowpuut-Universe/content/docs/mew/diagnostics.md:386 | error | E-EFF-003 |
| `site/diagnostics-20` | Meowpuut-Universe/content/docs/mew/diagnostics.md:404 | error | E-EFF-004 |
| `site/diagnostics-21` | Meowpuut-Universe/content/docs/mew/diagnostics.md:421 | error | E-EFF-005 |
| `site/diagnostics-22` | Meowpuut-Universe/content/docs/mew/diagnostics.md:436 | error | E-EFF-006 |
| `site/diagnostics-23` | Meowpuut-Universe/content/docs/mew/diagnostics.md:452 | error | E-REC-001 |
| `site/diagnostics-24` | Meowpuut-Universe/content/docs/mew/diagnostics.md:470 | error | E-BND-001 |
| `site/diagnostics-25` | Meowpuut-Universe/content/docs/mew/diagnostics.md:490 | error | E-TIR-003 |
| `site/diagnostics-26` | Meowpuut-Universe/content/docs/mew/diagnostics.md:512 | error | E-CAP-001 |
| `site/diagnostics-27` | Meowpuut-Universe/content/docs/mew/diagnostics.md:527 | error | E-CAP-003 |
| `site/diagnostics-28` | Meowpuut-Universe/content/docs/mew/diagnostics.md:542 | error | E-CRT-001 |
| `site/diagnostics-29` | Meowpuut-Universe/content/docs/mew/diagnostics.md:560 | error | E-SLT-004 |
| `site/host-deco-01` | Meowpuut-Universe/content/docs/mew/host-deco.md:107 | valid |  |
| `site/host-deco-02` | Meowpuut-Universe/content/docs/mew/host-deco.md:147 | valid |  |
| `site/host-deco-03` | Meowpuut-Universe/content/docs/mew/host-deco.md:192 | valid |  |
| `site/host-keyboard-canvas-01` | Meowpuut-Universe/content/docs/mew/host-keyboard-canvas.md:48 | valid |  |
| `site/host-keyboard-canvas-02` | Meowpuut-Universe/content/docs/mew/host-keyboard-canvas.md:127 | valid |  |
| `site/host-keyboard-canvas-03` | Meowpuut-Universe/content/docs/mew/host-keyboard-canvas.md:175 | error | E-CAP-003 |
| `site/host-keyboard-canvas-04` | Meowpuut-Universe/content/docs/mew/host-keyboard-canvas.md:198 | valid |  |
| `site/host-keyboard-theme-01` | Meowpuut-Universe/content/docs/mew/host-keyboard-theme.md:42 | valid |  |
| `site/host-keyboard-theme-02` | Meowpuut-Universe/content/docs/mew/host-keyboard-theme.md:130 | valid |  |
| `site/migrate-6-01` | Meowpuut-Universe/content/docs/mew/migrate-6.md:33 | valid |  |
| `site/migrate-6-02` | Meowpuut-Universe/content/docs/mew/migrate-6.md:69 | error | E-SHD-008 |
| `site/quickstart-01` | Meowpuut-Universe/content/docs/mew/quickstart.md:25 | valid |  |
| `site/quickstart-02` | Meowpuut-Universe/content/docs/mew/quickstart.md:42 | valid |  |
| `site/quickstart-03` | Meowpuut-Universe/content/docs/mew/quickstart.md:64 | valid |  |
| `site/quickstart-04` | Meowpuut-Universe/content/docs/mew/quickstart.md:92 | valid |  |
| `site/quickstart-05` | Meowpuut-Universe/content/docs/mew/quickstart.md:123 | valid |  |
| `site/quickstart-06` | Meowpuut-Universe/content/docs/mew/quickstart.md:164 | valid |  |
| `site/ref-draw-01` | Meowpuut-Universe/content/docs/mew/ref-draw.md:61 | error | E-EFF-006 |
| `site/ref-draw-02` | Meowpuut-Universe/content/docs/mew/ref-draw.md:71 | valid |  |
| `site/ref-draw-03` | Meowpuut-Universe/content/docs/mew/ref-draw.md:89 | valid |  |
| `site/tour-control-01` | Meowpuut-Universe/content/docs/mew/tour-control.md:30 | error | E-SYN-007 |
| `site/tour-control-02` | Meowpuut-Universe/content/docs/mew/tour-control.md:62 | error | E-BND-001 |
| `site/tour-control-03` | Meowpuut-Universe/content/docs/mew/tour-control.md:84 | valid |  |
| `site/tour-control-04` | Meowpuut-Universe/content/docs/mew/tour-control.md:116 | valid |  |
| `site/tour-effects-01` | Meowpuut-Universe/content/docs/mew/tour-effects.md:68 | valid |  |
| `site/tour-effects-02` | Meowpuut-Universe/content/docs/mew/tour-effects.md:107 | error | E-EFF-003 |
| `site/tour-effects-03` | Meowpuut-Universe/content/docs/mew/tour-effects.md:161 | error | E-CAP-001 |
| `site/tour-functions-01` | Meowpuut-Universe/content/docs/mew/tour-functions.md:33 | error | E-REC-001 |
| `site/tour-functions-02` | Meowpuut-Universe/content/docs/mew/tour-functions.md:63 | valid |  |
| `site/tour-header-01` | Meowpuut-Universe/content/docs/mew/tour-header.md:32 | valid |  |
| `site/tour-header-02` | Meowpuut-Universe/content/docs/mew/tour-header.md:62 | error | E-VER-003 |
| `site/tour-names-01` | Meowpuut-Universe/content/docs/mew/tour-names.md:76 | error | E-NAM-005 |
| `site/tour-names-02` | Meowpuut-Universe/content/docs/mew/tour-names.md:103 | error | E-NAM-003 |
| `site/tour-names-03` | Meowpuut-Universe/content/docs/mew/tour-names.md:116 | valid |  |
| `site/tour-params-01` | Meowpuut-Universe/content/docs/mew/tour-params.md:42 | valid |  |
| `site/tour-slots-01` | Meowpuut-Universe/content/docs/mew/tour-slots.md:51 | error | E-SLT-004 |
| `site/tour-slots-02` | Meowpuut-Universe/content/docs/mew/tour-slots.md:90 | valid |  |
| `site/tour-state-01` | Meowpuut-Universe/content/docs/mew/tour-state.md:68 | valid |  |
| `site/tour-state-02` | Meowpuut-Universe/content/docs/mew/tour-state.md:109 | error | E-MUT-004 |
| `site/tour-values-01` | Meowpuut-Universe/content/docs/mew/tour-values.md:63 | error | E-TYP-009 |
| `site/tour-values-02` | Meowpuut-Universe/content/docs/mew/tour-values.md:81 | valid |  |
| `site/tour-values-03` | Meowpuut-Universe/content/docs/mew/tour-values.md:132 | error | E-MUT-002 |
| `legacy/ugc_safety-01-as8` | crates/meowpuut-skin/src/ugc_safety.rs:242 with the header changed to @meow 8.0 | error | E-SHD-008 |
| `legacy/ugc_safety-01` | crates/meowpuut-skin/src/ugc_safety.rs:242 | legacy |  |
| `legacy/ugc_theme-01-as8` | crates/meowpuut-skin/tests/ugc_theme.rs:648 with the header changed to @meow 8.0 | valid |  |
| `legacy/ugc_theme-01` | crates/meowpuut-skin/tests/ugc_theme.rs:648 | legacy |  |
| `legacy/ugc_theme-02-as8` | crates/meowpuut-skin/tests/ugc_theme.rs:831 with the header changed to @meow 8.0 | error | E-SYN-004 |
| `legacy/ugc_theme-02` | crates/meowpuut-skin/tests/ugc_theme.rs:831 | legacy |  |
