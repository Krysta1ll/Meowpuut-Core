# 貢獻 / Contributing

歡迎回報問題和送 Pull Request。

- 問題：附上最小的 `.meow` 檔、`mew-check` 的輸出，以及你預期的結果。
- 修改：一個 PR 做一件事。送出前跑 `cargo test --locked` 對應的 crate；改到詞庫時另跑 `bash scripts/build-lexicon.sh` 和 README 列出的檢查。
- 測試：只為真的有邏輯的地方加測試（解析器、檢查規則、格式、VM、確定性），或重現你修的 bug。
- 相容性：`docs/mew/VERSIONS.md` 列出的凍結行為（語料庫與 golden 測試）改了就是破壞性變更，PR 要說明。
- 授權：送出的程式碼與資料以 MIT 授權。名稱和角色圖像見 `TRADEMARKS.md`、`ASSETS-LICENSE.md`。

---

Issues and pull requests are welcome.

- Issues: include the smallest `.meow` file, the `mew-check` output, and what you expected.
- Changes: one thing per PR. Run `cargo test --locked` for the crates you touched; lexicon changes also need `bash scripts/build-lexicon.sh` and the checks in the README.
- Tests: add them for real logic (parser, checker rules, formats, VM, determinism) or to reproduce the bug you fix.
- Compatibility: changing the frozen behaviour listed in `docs/mew/VERSIONS.md` (corpus and golden tests) is a breaking change; say so in the PR.
- Licence: contributions are under the MIT License. Names and character art: see `TRADEMARKS.md` and `ASSETS-LICENSE.md`.
