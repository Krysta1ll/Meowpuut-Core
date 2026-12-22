# 喵嗚版本與相容性 / Mew versions and compatibility

這次發布是 **Mew 8.0**（標籤 `mew-v8.0.0`）。程式裡唯一的版本來源是 `crates/meowpuut-script/src/version.rs`；每個格式的常數放在自己的編碼器旁，`version.rs` 只把它們集中列出。

This release is **Mew 8.0** (tag `mew-v8.0.0`). The one source of truth in code is `crates/meowpuut-script/src/version.rs`; each format keeps its constant next to its encoder and `version.rs` names them together.

| 項目 / Item | 版本 / Version | 程式 / Code | 文件 / Doc |
| --- | --- | --- | --- |
| 語言 / language (`@meow` header) | `@meow 8.0` | `version::LANGUAGE`, `version::HEADER` | spec §2 |
| MBC1 位元組碼 / bytecode | lang 8.0, cost table 1 | `mbc::format::COST_TABLE` | [MBC1.md](MBC1.md) |
| MDL1 繪圖清單 / draw list | 1；2（混色、粒子、路徑 / blend, particles, paths） | `drawlist::VERSION`, `VERSION_V2` | [MDL1.md](MDL1.md) |
| MDL1 v3 / v5（C0 凍結，尚未出貨 / frozen in C0, not shipped） | 3（P1 新 op 0x55–0x5D 與擴充 / P1 ops and extensions）；5（P2 0x5E BLUR_GROUP、samples_deck） | `drawlist::VERSION_V3`, `VERSION_V5`（驗證器已認得；`validate()` 預設上限仍是 2 / validator knows them; `validate()` still caps at 2） | [MDL1.md](MDL1.md) §3.5–§3.9 |
| MDL1 v4（皮膚包，尚未出貨 / skin packs, not shipped） | 0x5F POSE、0x60 RIG、向內的陰影、粗體與字距 / motion, inside shadows, bold, letter spacing | `drawlist::VERSION_V4` | [MDL1.md](MDL1.md) §3.9 |
| THM1 主題資料包 / theme pack | 容器 1，各區段 1（凍結，尚未實作 / frozen, not implemented） | C2 | [THM.md](THM.md) |
| MLI1／MLY1／MLC1 版型 / layout | 1（凍結，尚未實作 / frozen, not implemented） | C3 | [LAYOUT.md](LAYOUT.md) |
| Mew v2 C ABI | `MKD_ABI_VERSION 2`（`MEOWPUUT_MEW_V2_DRAFT` 草稿 / draft） | C2 | [MDL1.md](MDL1.md) §13 |
| MSB1 結構化存檔 / structured save | 1 | `mbc::save_msb1::MSB1_VERSION` | spec §16.5a |
| 衣服表 / garment table | 1 | `outfit::tables::GARMENTS_VERSION` | — |
| MGA1 衣服資產 / garment asset | 1 | `meowpuut_garment::MGA1_VERSION` | — |
| 舊版主題 / legacy themes | `@meow` 2.1–6.0 | 舊路徑，輸出逐位元組不變 / legacy path, byte-identical output | — |
| Rust crates | 0.8.0（workspace） | `Cargo.toml` | 不發到 crates.io / not on crates.io |

## 穩定的部分 / Stable

- 語言表面：8.0 檔頭能通過檢查的程式，在 8.x 內繼續通過，行為不變。/ Language surface: a program that checks under `@meow 8.0` keeps checking and behaving the same within 8.x.
- 格式：MBC1（cost table 1）、MDL1 v1/v2、MSB1 v1、MGA1 v1 的位元組佈局。新增欄位要升版本號。/ Byte layouts of MBC1 (cost table 1), MDL1 v1/v2, MSB1 v1, MGA1 v1; any layout change bumps the number.
- MDL1 未知 opcode：在宣告版本內出現就整份拒絕（MDL1.md §3.5），不再依 `size_bytes` 跳過。/ An unknown opcode within the declared MDL1 version rejects the whole list; it is no longer skipped by `size_bytes`.
- 宿主權限表（`host/table.rs`）裡保護隱私與安全的能力邊界：只會收緊，不會放寬。/ The privacy and safety capability boundaries of the host grant table may only get stricter.
- 資源預算（`limits.rs` 與宿主表的預算：圖片槽、解碼大小、語言上限、op 數）可以隨格式版本調整；已出貨版本的預算不變，放寬資源不等於放寬任何能力。/ Resource budgets (image slots, decode size, language limits, op counts) may change with a format version; a shipped version keeps its budgets, and a larger budget never grants a capability.
- wasm 匯出（`mew_*`）的名稱與 JSON 文件欄位：只增不改。/ wasm exports and their JSON fields: additive only.

## 不穩定的部分 / Unstable

- Rust 的 crate API（`pub` 項目）。宿主應該走 C 介面或 wasm 介面。/ Rust crate APIs; hosts use the C or wasm interface.
- 診斷訊息的文字（代碼 `E-…`／`W-…`／`N-…` 穩定，文字可能改）。/ Diagnostic wording (codes are stable).
- 衣服烘焙（`pet.outfit`、`pet.pattern`）、遊樂場宿主 `web.playground`：見 [CHANGELOG](../../CHANGELOG.md) 的已知限制。/ Outfits and the playground host: see known limitations.

## 凍結行為的定義 / Conformance

下面的測試定義了 8.0 的行為。之後的改動讓它們失敗，就是破壞性變更，要升版本號並寫進 CHANGELOG。
The tests below define 8.0. A later change that makes one fail is a breaking change by definition.

| 測試 / Test | 範圍 / Covers |
| --- | --- |
| `crates/meowpuut-script/tests/corpus.rs` + `tests/corpus/` | 規格、網站、Studio 與舊版範例逐案的診斷與展開結果 / every spec, site, Studio and legacy example |
| `crates/meowpuut-script/src/shade/tests.rs` + `tests/golden/fabric/` | 布料著色器在各後端的畫面 / fabric shader output per backend |
| `crates/meowpuut-script/tests/s4_legacy.rs`（`--features legacy-differential`） | 舊版 2.1–6.0 輸出逐位元組不變 / legacy output byte-identical |
| `crates/meowpuut-script/tests/mbc_*.rs`, `g*_*.rs`, `cap_g*.rs` | MBC1 驗證、VM、各能力 / verifier, VM, capabilities |
| `crates/meowpuut-kdl/tests/` + `Tests/kdl-goldens/`, `Tests/mdl1-v2/` | MDL1 參考光柵器畫面 / reference rasterizer pixels |
| `crates/meowpuut-garment/tests/bake.rs` + CI `garment-determinism` | MGA1 在各架構、執行緒數與 wasm32 上位元一致 / bit-identical bake |
| `Tests/import_corpus/wasm-golden.mjs` | wasm 介面的輸出 / wasm ABI output |
