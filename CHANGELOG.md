# 變更記錄 / Changelog

## Mew 8.0 — `mew-v8.0.0`

第一次公開喵嗚（Mew）。版本與相容性見 [docs/mew/VERSIONS.md](docs/mew/VERSIONS.md)。
First public release of Mew. Versions and compatibility: [docs/mew/VERSIONS.md](docs/mew/VERSIONS.md).

### 新增 / Added

- `@meow 8.0` 前端：詞法、語法、正規化、格式化、型別與效果檢查、靜態預算、常數折疊、展開；附中英診斷。/ Front end with bilingual diagnostics.
- MBC1 位元組碼、驗證器與有燃料上限的 VM；計時器、粒子、結構化存檔（MSB1）、觸控手勢、傾斜（使用者開啟才有）、震動樣式、合成音效。/ Bytecode, verifier and fuel-limited VM with timers, particles, MSB1 saves, gestures, opt-in motion, haptic patterns, synthesized sound.
- 繪圖：MDL1 v1/v2（混色模式、路徑、本機圖片、多行文字、粒子）與參考光柵器 `meowpuut-kdl`。/ MDL1 v1/v2 draw lists and the reference rasterizer.
- 內建皮膚改用 Mew 寫成（`skins/builtin/`）。/ Built-in skins written in Mew.
- MDL1／字景 C 介面：`mkd_built_clock_hz`、`mkd_glyph_show`／`mkd_glyph_hide`／`mkd_glyph_release`；`MKDLayoutState` 現為 88 位元組。/ MDL1/字景 C ABI: `mkd_built_clock_hz`, `mkd_glyph_show/hide/release`; `MKDLayoutState` is now 88 bytes.
- 網頁遊樂場的 wasm 介面 `meowpuut-script-wasm` 與文件站產生器 `mew-sitegen`。/ wasm ABI for the playground and the docs site generator.
- 舊版 `@meow` 2.1–6.0 主題照舊可用，輸出逐位元組不變。/ Legacy themes unchanged, byte for byte.

### 變更 / Changed

- `meowpuut-ffi` 只宣告 `rlib`。要 C 函式庫：`cargo rustc --locked --release -p meowpuut-ffi --crate-type staticlib`（或 `cdylib`）。/ `meowpuut-ffi` declares `rlib` only; build a C library with `cargo rustc --crate-type staticlib` (or `cdylib`).
- 九宮格：輸入中鎖定的字母當聲母讀，在鎖定的音節裡按退格不再丟掉候選。/ Nine-key: a locked letter mid-input reads as an initial, so backspace inside a locked syllable keeps candidates.
- `meowpuut-ffi` 新 feature `lexicon-zstd`（`mp_lexicon_zstd_decode_fd`，Android 用來解壓 zstd 詞庫）。/ New `lexicon-zstd` feature for decoding zstd lexicon assets on Android.
- 寵物與活動（`meowpuut-pets`、`meowpuut-activity`，C 介面 `mp_pets_*`、`mp_room_*`、`mp_desk_*`、`mp_pulse_*`、`mp_achievements_*`、`mp_activity_*`、`mp_sync_*`）是產品程式，不再在本倉庫。/ The pets and activity crates and their C functions are product code and no longer in this repository.

### 已知限制 / Known limitations

- 小貓衣服只有語言層：`pet.outfit`、`pet.pattern` 宿主介面與 MGA1 烘焙程式碼在本倉庫，衣服表是佔位內容，App 目前沒有衣裝。/ Outfits are language-level only: the `pet.outfit`/`pet.pattern` host contract and the MGA1 baker are here, the garment table is a placeholder, and the apps do not ship outfits yet.
- `web.playground` 宿主：wasm 端完整，網頁端的 Worker 隔離與 WebGPU 重播在網站倉庫，不在本倉庫。/ Playground: the wasm side is complete; the web page lives outside this repository.
- 規格全文（[LANGUAGE](docs/mew/LANGUAGE.md)、[CANVAS](docs/mew/CANVAS.md)、[HOSTS](docs/mew/HOSTS.md)、[AI_PROMPTS](docs/mew/AI_PROMPTS.md)）是公開版：拿掉了內部規劃紀錄，規範內容不變。/ The full spec in `docs/mew/` is the public edition: internal planning notes removed, normative content unchanged.
