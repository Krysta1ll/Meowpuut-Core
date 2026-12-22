# 倉庫關係 / Repositories

公開的只有本倉庫：引擎、詞庫、喵嗚。其他倉庫是封閉的，按固定的提交使用本倉庫；本倉庫不依賴任何封閉的東西。
Only this repository is open source: the engine, the lexicon and Mew. Closed repositories use it at a pinned commit; it depends on nothing closed.

| 倉庫 / Repository | 是什麼 / What | 公開 / Visibility | 怎麼用本倉庫 / How it uses Core |
| --- | --- | --- | --- |
| **Meowpuut-Core**（本倉庫） | 引擎、詞庫、喵嗚 / engine, lexicon, Mew | 公開，MIT / public, MIT | — |
| [Meowpuut](https://github.com/Krysta1ll/Meowpuut) | 下載、安裝說明、問題回報 / downloads, install guide, issues | 公開，沒有原始碼 / public, no source | 不直接使用 / none directly |
| Meowpuut-Desktop | Mac 與 Windows 客戶端 / macOS and Windows clients | 私人 / private | `Engine` 子模組固定提交 / submodule pin |
| Meowpuut-iOS | iOS／iPadOS App 與鍵盤 | 私人 / private | `Engine` 子模組固定提交，C 介面 `meowpuut.h`；寵物程式在封閉的疊加層 / pets code in a closed overlay |
| Meowpuut-Android | Android App 與輸入法 | 私人 / private | `Engine` 子模組固定提交，JNI 經 C 介面；寵物程式在封閉的疊加層 / pets code in a closed overlay |
| 網站 / website | meowpuut.com、遊樂場、文件站 / site, playground, docs | 封閉 / closed | 建置時執行 `mew-sitegen`，載入 `meowpuut-script-wasm` |
| 皮膚工作室 / skin studio | 皮膚編輯與簽署 / editing and signing skins | 封閉 / closed | Rust 相依 `meowpuut-skin` |
| 其他 / others | 小貓助手、桌面寵物、遊戲、裝飾 / cat assistant, desktop pets, game, decorations | 封閉 / closed | 不直接使用 / none directly |

```mermaid
graph LR
  Desktop[Meowpuut-Desktop] --> Core[Meowpuut-Core]
  iOS[Meowpuut-iOS] --> Core
  Android[Meowpuut-Android] --> Core
  Site[website] --> Core
  Studio[skin studio] --> Core
```

箭頭是「依賴」。Arrows mean "depends on".

## 本倉庫內的依賴 / Dependencies inside this repository

由 `cargo metadata` 得出（一般相依；`?` 是可選）。From `cargo metadata` (normal dependencies; `?` is optional).

| 部分 / Part | crate | 依賴本倉庫的 / Depends on (in this repo) |
| --- | --- | --- |
| 共用規則 / shared rule | `meowpuut-flags`（旗幟規則 / the flag rule） | 無 / nothing |
| 引擎 / engine | `meowpuut-core` | `meowpuut-flags` |
| 詞庫 / lexicon | `scripts/build-lexicon.sh`（Python＋macOS `swiftc`）、`DataSources/`、`Resources/Lexicon/` | 不用任何 crate；產出的 `mimo_base.bin` 由引擎讀取 / no crate; the engine reads its output |
| 詞庫 / lexicon | `meowpuut-lexicon` | `meowpuut-core` |
| 喵嗚 / Mew | `meowpuut-script` | `meowpuut-skin?`（舊版差分測試 / legacy differential） |
| 喵嗚 / Mew | `meowpuut-glyph` | 無 / nothing |
| 喵嗚 / Mew | `meowpuut-kdl`、`meowpuut-zijing`、`meowpuut-garment` | 只有喵嗚的 crate / Mew crates only |
| 喵嗚 / Mew | `meowpuut-theme-import` | `meowpuut-script`、`meowpuut-skin` |
| 喵嗚 / Mew | `meowpuut-script-wasm`、`mew-sitegen` | 只有喵嗚的 crate（經 theme-import 用到 `meowpuut-skin`）/ Mew crates (and `meowpuut-skin` through theme-import) |
| 皮膚驗證 / skin verifier | `meowpuut-skin` | `meowpuut-flags` |
| 輸入法客戶端 / IME client | `meowpuut-client` | `meowpuut-core`、`meowpuut-lexicon` |
| C 介面 / C ABI | `meowpuut-ffi` | `meowpuut-core`；按 feature 加喵嗚的 crate 與 `meowpuut-skin` / plus, by feature, the Mew crates and `meowpuut-skin` |

規則 / Rules:
- 詞庫依賴引擎（`meowpuut-lexicon` → `meowpuut-core`）；引擎不依賴詞庫的程式，只讀它產出的檔案。The lexicon depends on the engine; the engine depends on no lexicon code, it only reads the files the lexicon build writes.
- 喵嗚不依賴引擎，也不依賴詞庫；它在喵嗚以外唯一用到的是皮膚驗證 `meowpuut-skin`（以及經它用到的旗幟規則 `meowpuut-flags`）。Mew depends on neither the engine nor the lexicon; outside Mew it uses only the skin verifier `meowpuut-skin` (and, through it, the flag rule `meowpuut-flags`).
- 只有 C 介面 `meowpuut-ffi` 把三者接在一起。Only the C ABI `meowpuut-ffi` joins them.
- 旗幟規則 `meowpuut-flags` 是沒有任何依賴的葉節點：引擎（不主動提供的字詞）、皮膚驗證（主題與皮膚名稱，經它也包括喵嗚）和封閉的活動 crate 用同一條規則，彼此不必互相依賴。它的測試也檢查倉庫裡受版控的文字檔都不含旗幟。The flag rule `meowpuut-flags` is a leaf with no dependencies: the engine (the never-volunteer filter), the skin verifier (themes and skin names, and so Mew) and the closed activity crate share one rule without depending on each other. Its tests also check that no tracked text file of the repository holds a flag.
- 寵物與活動（App 的產品功能）不在本倉庫，本倉庫沒有任何東西依賴它們；App 用的程式庫在封閉的疊加層加上它們的 C 介面，標頭除這一段外與公開的 `meowpuut.h` 相同。Pets and activity (product features of the apps) are not in this repository and nothing here depends on them; the apps' library adds their C exports in a closed overlay, whose header is the public `meowpuut.h` plus that one section.
