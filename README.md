<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/header-dark.svg">
  <img src="assets/header-light.svg" width="100%" alt="Meowpuut Core">
</picture>

# 喵撲核心 Meowpuut Core

[喵撲輸入法](https://github.com/Krysta1ll/Meowpuut)的引擎和詞庫，還有拿來寫皮膚的語言喵嗚（Mew）。各平台的喵撲都用這一份。

This is the engine and lexicon behind the Meowpuut input method, plus Mew, the language its skins are written in. The docs are mostly in Chinese.

## 編譯

需要 Rust。詞庫要在 macOS 上編，另外需要 Python 3 和 Swift。

```sh
cargo build --locked --release --workspace
bash scripts/build-lexicon.sh
cargo test --locked --workspace
```

測試會用到詞庫，所以先編詞庫再跑測試。詞庫輸出在 `.build/lexicon/`。

要接到別的程式，用 C 介面 [`meowpuut.h`](crates/meowpuut-ffi/include/meowpuut.h)，靜態函式庫這樣編：

```sh
cargo rustc --locked --release -p meowpuut-ffi --crate-type staticlib
```

## 喵嗚

喵嗚的檔案副檔名是 `.meow`，可以寫鍵盤皮膚，也可以寫在鍵盤裡玩的小遊戲。它跑在沙盒裡，每次能執行的步數有上限，拿不到使用者打的字，也不能連網或讀檔案。

檢查一個皮膚有沒有寫錯：

```sh
cargo run -p meowpuut-script --example mew-check -- skins/builtin/classic.meow
```

不想裝東西的話，[遊樂場](https://meowpuut.com/play/)可以直接在瀏覽器裡寫。教學在[文件站](https://meowpuut.com/docs/)，完整規格在 [docs/mew/LANGUAGE.md](docs/mew/LANGUAGE.md)。

## 目錄

| 位置 | 內容 |
| :-- | :-- |
| `crates/meowpuut-core` | 拼音、注音、日語的解析、斷詞和候選排序 |
| `crates/meowpuut-lexicon` | 詞庫 |
| `crates/meowpuut-ffi` | C 介面 |
| `crates/meowpuut-script` | 喵嗚的編譯器和虛擬機 |
| `crates/meowpuut-kdl` | 把喵嗚皮膚畫成鍵盤 |
| `crates/meowpuut-skin` | 皮膚的驗證和安裝 |
| `DataSources` | 詞庫的原始資料 |
| `skins/builtin` | 內建皮膚，想學喵嗚可以從這裡看起 |

## 授權

程式碼是 [MIT](LICENSE)。詞庫用到的公開資料各有自己的授權，來源列在 [THIRD_PARTY.md](THIRD_PARTY.md)。

貓的圖和喵撲的名稱不包含在 MIT 裡，見 [ASSETS-LICENSE.md](ASSETS-LICENSE.md) 和 [TRADEMARKS.md](TRADEMARKS.md)。
