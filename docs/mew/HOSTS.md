# 喵嗚（Mew）宿主設定檔 · `@meow 8.0`

狀態：規範，`@meow 8.0` 宿主設定檔（公開版）。本文的 ` ```meow ` 範例收在語料庫 `crates/meowpuut-script/tests/corpus/docs/`，由 `cargo test -p meowpuut-script --test corpus` 檢查。
所有預算、尺寸、速度數字都是起始值，一律標「未驗證」，除非該列註明出自平台文件。

> 語言名稱：喵嗚／Mew。檔頭是 `@meow`、副檔名是 `.meow`、圍欄標籤是 ```meow。可分享單位稱「喵罐（cart）」。

本文是 `LANGUAGE.md` 的姊妹文件，規範性。它填的是 `LANGUAGE.md` §8.1 那張 `HostProfile` 表：每個宿主的層級、執行方式、能力、事件、view、`cart` 鍵、座標空間、預算、失敗行為，以及 iOS／Android 的實際落差。

- 與 `LANGUAGE.md` 衝突時，**以 `LANGUAGE.md` 為準**。
- **本文 §3 是繪圖簽名、封閉列舉（`Cat`、`Pose`、`Icon`）、片語表 `L.*`、資料欄位的唯一定義**。
- **`keyboard.canvas` 的唯一規範是 `CANVAS.md`**。本文 §7 只有設定檔摘要、平台對照和一個範例；pad、輸入、聲音、進出、隱私論證都在那裡。第 1 版的本文自己寫了一套不同的 pad 模型（舞台下方的獨立 pad 區、`three`／`piano`／`grid`、單指），已經取消。

路徑縮寫：`L§n` = `LANGUAGE.md` 第 n 節；`C§n` = `CANVAS.md` 第 n 節。

---

## 0. 一頁摘要

| 宿主 | 最高層級 | 執行方式 | iOS 上實際是什麼 | Android 上實際是什麼 |
| --- | --- | --- | --- | --- |
| `keyboard.theme`（靜態） | T1 | `BakeTheme` → `MDL1` | 現況：擴充套件連結 `script-vm`（`build-rust.sh` 以 `--features kdl,script-vm` 建置），主題 `view` 在擴充套件內依 `mkd_built_clock_hz` 重跑前端。目標（C1／C2）：主 app 編成 `THM1`，擴充套件只用 Core 固定程式組 `MDL1` 並重播，從不求值 Mew（[THM.md](THM.md)）；`theme.json` 僅留作 `@meow 6.x` 相容路徑 | 同左（AGSL／GLES3 通用 GPU 重播器） |
| `keyboard.theme`（反應效果） | T1 | 編譯成著色器 → `MDL1` | Metal，即時（`SHADE`／`SHADE_RECT` + `SHADER_DEF`）；可見期間持續依更新率運行 | AGSL（API 33+）／GLES 3（API 26–32）即時運行；共用同一 `MDL1` |
| `keyboard.canvas` | T2 | `Live` VM | 鍵盤擴充套件內（§7.2）；主 app 播放器只做 Studio 預覽 | IME 內的子 View |
| `deco.wallpaper` | T2／降級烘焙 | `Live` 或海報 | **只能匯出靜態圖**，使用者手動設定 | `WallpaperService` 即時執行 |
| `deco.widget` | T1 | `BakeViews` | 預烘時間軸，擴充套件只重播 | 更新當下求值，烘成點陣圖 |
| `deco.island` | T1 | `BakeViews` | Live Activity：狀態 × 步數 × 呈現位置的矩陣 | 只有少數工作階段能對應到 Live Updates 的罐頭樣式 |
| `deco.lock` | T1 | `BakeViews` | 鎖定畫面的 accessory 小工具 | 鎖定畫面小工具是否上線「未驗證」 |
| `deco.icon` | T1 | `BakeViews`（點陣圖） | 匯出 PNG，使用者用捷徑加到主畫面 | 匯出 PNG／釘選捷徑 |
| `deco.charge` | T2／降級烘焙 | `Live` 或海報 | 沒有系統介面；只能在主 app 內播放或走動態島 | 在自家動態桌布引擎裡當一層 |
| `deco.pet` | T2／降級烘焙 | `Live` 或海報序列 | 烘成小工具／動態島的姿勢序列 | 在自家動態桌布引擎裡當一層 |
| `kit` | T0 | 只有資料 | — | — |

三個最重要的誠實結論：

1. **iOS 上真正「活著」的喵嗚程式只有兩個地方**：主 app 內，以及鍵盤擴充套件的畫布（§7.2）。桌布、小工具、動態島、鎖定畫面、圖示在 iOS 全部是烘好的資料。
2. **小工具與動態島不會自己前進。** 兩次烘焙之間，只有時鐘、倒數、進度條這三種系統自我更新的元件是新鮮的（§4.5）。動態島的步數只有在 app 取得執行時間時才會變（§9.4）。
3. **Android 的「島」不是自由畫布。** Live Updates 禁止自訂 view 與上色，所以 `deco.island` 的繪圖在 Android 幾乎用不上。

---

## 1. 讀表須知

每個宿主一節，固定九個小節：設定檔、執行方式、能力與 API、資料來源、預算、生命週期、失敗行為、平台對照、範例。`keyboard.theme` 在 `@meow 8.0` 由 Mew 前端直接降階至 `MDL1`（`theme.json` 僅作為 `@meow 6.x` 舊版相容路徑保留），且所有內建官方皮膚皆走同一條 `@meow 8.0` 前端、能力預算與 `MDL1` 管線，無隱藏原生特權（§5.10）。

預算表的「依據」欄有三種寫法：

- **沿用**：`LANGUAGE.md` §17 已經定的數字，本文照抄。
- **平台**：出自平台文件或既有程式碼。
- **推論**：本文新定的起始值，沒有實測。

---

## 2. 所有宿主共用的規則

### 2.1 授予矩陣

列是能力（`L§8.2` 的綁定名字），欄是宿主。`●` 授予；空白不授予。`device` 與 `kit` 全部授予。

| 能力 | `keyboard.theme` | `keyboard.canvas` | `deco.widget` | `deco.island` | `deco.lock` | `deco.icon` | `deco.wallpaper` | `deco.charge` | `deco.pet` | `web.playground` | `kit` |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `kit` | ● | ● | ● | ● | ● | ● | ● | ● | ● | ● | ● |
| `device` | ● | ● | ● | ● | ● | ● | ● | ● | ● | ● | |
| `draw` | | ● | ● | ● | ● | ● | ● | ● | ● | ● | |
| `cats` | | ● | ● | ● | ● | ● | ● | ● | ● | ● | |
| `text` | ● | | ● | ● | ● | ● | | | | 模擬 | |
| `time` | | ● | | | | | ● | ● | ● | ● | |
| `rand` | | ● | | | | | ● | ● | ● | ● | |
| `clock` | | ● | ● | ● | ● | ● | ● | ● | ● | ● | |
| `date` | | ● | ● | ● | ● | ● | ● | ● | ● | ● | |
| `battery` | | | ● | ● | ● | ● | ● | ● | ● | 模擬 | |
| `session` | | | | ● | | | | | | 模擬 | |
| `pads` | | ● | | | | | | | | ● | |
| `touch` | | ● | | | | | | | ●（只有 Android、只有點一下） | ● | |
| `save` | | ● | | | | | ● | ● | ● | ● | |
| `sfx` | | ● | | | | | | | | ● | |
| `haptic` | | ● | | | | | | | | ●（Vibration API） | |
| `asset` | ●（烘成背景） | ● | ● | ● | ● | ● | ● | ● | ● | ● | |
| `particles` | | ● | | | | | ● | ● | ● | ● | |
| `motion` | | ●（選擇性） | | | | | ●（Android Live，選擇性） | | ●（選擇性） | ●（選擇性） | |
| `typing_signals` | **是** | 否 | 否 | 否 | 否 | 否 | 否 | 否 | 否 | 否 | 否 |

- 這張表就是 `L§8.2` 的「8.0 授予的宿主」欄展開，兩者必須一致（測試 H1）。
- `L§8.1` 的不變量在這張表上成立：唯一 `typing_signals == true` 的是 `keyboard.theme`，它沒有 `save`／`pads`／`touch`／`sfx`／`haptic`／`time`／`particles`／`motion`，最高 T1。它只有 `asset`：唯讀輸入、沒有輸出管道，圖片在主 app 烘成背景，程式拿不到像素（`L§9.5`）。
- `web.playground` 欄的「模擬」：該能力只在模擬授予它的宿主時存在，值由遊樂場的模擬面板給（§18）。
- `motion` 的「選擇性」：使用者逐個喵罐開啟，預設關閉（`C§7.5`）。
- 第 2 版的三個改動：畫布有 `clock`／`date`；`deco.*` 的三個 Live 宿主有 `save`，`deco.pet` 另有 Android 的點擊；**三個 Live 宿主不再有 `text`**（它們會出現在全螢幕或鎖定畫面，自由文字是仿冒系統介面最直接的工具）。
- `L.*` 片語表不是能力，所有有 `draw` 的宿主都有。

### 2.2 事件與 view 名稱

| 宿主 | 核心以外的事件 | 必要的 view | 可選的 view |
| --- | --- | --- | --- |
| `keyboard.theme` | 無 | 無（寫 `view` 是 `E-TIR-002`） | — |
| `keyboard.canvas` | `press(p)`、`release(p)`、`touch(t)` | `view`（不具名） | — |
| `deco.widget` | 無 | `cart.sizes` 列出的每一個：`small`、`medium`、`large` | — |
| `deco.island` | 無 | `compactLeading`、`compactTrailing`、`minimal`、`expanded`、`lock` | — |
| `deco.lock` | 無 | `cart.sizes` 列出的每一個：`circular`、`rectangular` | — |
| `deco.icon` | 無 | `view`（不具名） | — |
| `deco.wallpaper`／`charge` | 無 | `view`（不具名） | — |
| `deco.pet` | `touch(t)`（只有 Android；`t.phase` 永遠是 `"down"`，§14.3） | `view`（不具名） | — |
| `web.playground` | 被模擬宿主的事件；原生模式是 `press(p)`、`release(p)`、`touch(t)` | 被模擬宿主的 view；原生模式是 `view`（不具名） | — |

核心事件 `on timer(e)`（`L§6.7`）在所有有 `time` 能力的宿主都可用。

- 少了必要的 view 是 `E-TIR-004`（於檔頭回報；例如檔頭為 `for keyboard.canvas` 卻未寫 `view` 會被拒絕，主題應歸屬於 `keyboard.theme`）；多了宿主不認得的 view 名是 `E-TIR-002`，訊息列出這個宿主有的名字。
- `on action(a)` 在 8.0 **沒有任何宿主授予**。名字保留給以後的互動式小工具。
- `deco.island` 的五個 view 全部必要，因為 Apple 要求五種呈現都要提供。

### 2.3 `cart` 鍵的值域

`L§9.2` 的宿主專屬鍵，值域在這裡定（`pads` 例外：它的唯一定義在 `C§6.2`，這裡只是引用）。寫在不認得該鍵的宿主，或值不在值域內，是 `E-CRT-001`。**`rate` 的預設值只定義在這張表**。

| 鍵 | 宿主 | 值 | 預設 |
| --- | --- | --- | --- |
| `needs`、`poster` | 除 `kit` 外全部（`poster` 只在有 `state` 的程式有意義；`for kit` 檔案只允許單一 `kit { }` 區塊，寫 `cart` 報 `E-TIR-001`，§15.1） | `L§9.2` | — |
| `rate` | `keyboard.canvas`；`deco.wallpaper`／`charge`／`pet`；`web.playground` | `12`、`24`、`30`、`60`（`keyboard.canvas` 與 `web.playground` 照宣告；其他地方夾到 30） | `keyboard.canvas` `30`；`deco.wallpaper` `12`；`deco.pet` `12`；`deco.charge` `24`；`web.playground` 同被模擬宿主，原生模式 `60` |
| `pads` | `keyboard.canvas` | 版面 `none`、`one`、`two`、`keys`，可接樣式 `outline`、`hidden`（`C§6.2`、`C§6.3`） | `one` |
| `posterLoop` | `keyboard.canvas`、`web.playground` | 0–6：選單動態海報的秒數（`L§8.5`）；0 = 只有靜態海報 | `0` |
| `sizes` | `deco.widget` | `small`、`medium`、`large` 的子集 | `small` |
| `sizes` | `deco.lock` | `circular`、`rectangular` 的子集 | `circular` |
| `refresh` | `deco.widget`、`deco.lock` | `5min`、`15min`、`30min`、`60min`、`180min`、`daily` | `30min` |
| `entries` | `deco.widget`、`deco.lock` | 每天的項目數，1–48（`deco.lock` 最多 24） | 由 `refresh` 導出（§4.4） |
| `entries` | `deco.pet`、`deco.charge`、`deco.wallpaper`（只影響降級烘焙） | 1–8：海報序列的張數（§4.7） | `1` |
| `session` | `deco.island` | `focus`、`countdown`、`charge`、`outing` | 必填 |
| `states` | `deco.island` | 1–6 個識別字 | `active` |
| `steps` | `deco.island` | 1–8 | `1` |

### 2.4 座標空間

| 宿主 | `ViewSpace` | 原點與單位 |
| --- | --- | --- |
| `keyboard.canvas` | `Fixed{320, 160}` | 左上原點，邏輯單位。宿主等比縮放到三排字母鍵的區域（`C§6.1`） |
| `web.playground` | 被模擬宿主的空間；原生模式 `Fixed{320, 160}` | 同 `keyboard.canvas` |
| `deco.icon` | `Fixed{108, 108}` | 取自 Android 自適應圖示的 108 dp，安全區是中央 66×66 |
| 其他有 `draw` 的宿主 | `Box` | 左上原點，單位是 pt（iOS）／dp（Android）；`box.w`、`box.h` 在烘焙或建立時給定 |

所有宿主都是左上原點、y 向下、角度弧度制且順時針為正（配合 `L§10.4` 的著色器慣例）。

### 2.5 預算的共同部分

`L§17.2` 的全域上限對每個宿主都成立，這裡只重述和宿主有關的三條：

| 項目 | 值 | 依據 |
| --- | --- | --- |
| 原始碼 | 32 KiB（沒有程式層項目的 T0 檔案 64 KiB）；token 6000，所有宿主 | 沿用 |
| 分享碼 | `MPT3-` ≤ 44 KiB；純 T0 主題仍是 `MPT2-` ≤ 24 KiB | 沿用；`MAX_SHARE_CODE_LEN` |
| 單一 VM 實體 | ≤ 256 KiB，`create` 之後不再配置 | 沿用 |

本文新增的共同上限（推論，未驗證）：

| 項目 | 值 | 理由 |
| --- | --- | --- |
| 單一 `.mdl` 繪圖清單 | 指令上限 × 64 位元組，向上取到 4 KiB 的倍數；任何宿主最多 32 KiB | 多數指令 24–36 位元組，64 是含文字的保守平均。重播器先看 `byte_len`，超過就不讀 |
| 一個元件的 `views/` 目錄 | 繪圖清單 ≤ 2 MiB；點陣圖後備 ≤ 8 MiB | App Group 是共用空間。最壞情況的小工具（48 項目 × 3 尺寸 × 2 外觀 × 16 KiB）是 4.5 MiB，所以烘焙器對相同內容的清單去重（依位元組雜湊），仍超過就先提高 `refresh`、再減少涵蓋天數，最後報 `E-BUD-004`。點陣圖後備另有規模限制（§8.5） |
| 一個元件的清單數 | ≤ 672 | 沿用（`L§17.4`） |
| 一個 kit 內的元件數 | 每種宿主 ≤ 4 個、總共 ≤ 16 個 | 管理畫面放得下；和 `MAX_UGC_INSTALLED = 32` 同一量級 |

### 2.6 失敗行為的共同原則

1. **匯入時能擋的就在匯入時擋。** `view`、插槽、著色器的靜態上界超過預算是 `E-BUD-001`，元件根本裝不起來，所以烘焙宿主在執行期不會有燃料問題（`L§6.4`）。
2. **執行期只有三種錯誤**：`R-FUEL`、`R-DRAW`、`R-AREA`（`L§6.6`）。`R-DRAW`／`R-AREA` 一律「丟掉超出的指令，畫面照出」。`R-FUEL` 只發生在 `on` 處理器，狀態回滾。
3. **使用者永遠看得到東西。** 每個元件都有海報或上一次成功的烘焙；失敗時宿主退回它，不會顯示空白或錯誤文字塞滿的畫面。
4. **錯誤卡片是宿主畫的**，不是腳本畫的。卡片有「複製修復提示」「移除」「檢舉」。
5. **系統介面上不顯示診斷文字。** 小工具、動態島、鎖定畫面、桌布只顯示上一次成功的結果；診斷只出現在主 app 的元件頁。理由：這些地方別人看得到，而且放不下。

### 2.7 硬安全不變量與擴充能力的安全規則（規範）

擴充能力（§2.1 的 `asset`、`particles`、`motion` 與 `web.playground`）**不影響下面五條不變量，沒有任何例外**（`L§8.6` 第 12 點）。每個宿主實作新能力時，必須附一個證明該不變量仍成立的否定測試（§17 H14）。

| 不變量 | 強制位置 |
| --- | --- |
| 1. 程式拿不到打字內容、按鍵身分或標籤 | `MPLEvent` 沒有可攜帶它們的欄位（`L§16.5`）；`typing_signals` 宿主拿不到任何可輸出或可持久化的管道（§2.1、`L§8.1`） |
| 2. 敏感／密碼欄位永不執行任何腳本 | 宿主在叫出鍵盤時判斷（`C§4.5`）；畫布入口隱藏、主題退回內建靜態樣式 |
| 3. 腳本沒有網路、IPC、任意檔案、剪貼簿 | VM 沒有對應指令；位元組碼驗證器拒絕未知宿主呼叫；`asset.image` 只接受宿主挑選或內建的內容定址圖；`MSB1` 只寫自己的檔 |
| 4. 燃料、記憶體、閃爍、音量上限 | Rust 端強制（`L§17`、`L§16.4a`、`C§9.3`）；宿主只能**收緊**，不能放寬 |
| 5. 傳播端內容安全（§2.8） | 分享、上傳、網站、AI 產生器的出口過文字與圖片審查；本機自用不審查 |

每一項擴充能力的安全規則：

| 能力 | 風險 | 規則 |
| --- | --- | --- |
| `while` | 卡死宿主執行緒 | 每圈 ≥ 2 燃料；燃料耗盡即回滾或丟該格（`L§6.3`）；著色器內禁止 |
| `draw.path`、混合模式 | 面積攻擊、閃爍繞過 | 點數上限、`mode ≥ 4` 面積 ×2；閃爍在合成之後量（`C§8.6`） |
| 多行文字 | 仿冒系統介面、自由文字 | 文字來源規則不變：Live 宿主沒有字串字面量（`keyboard.theme` 自 C6 起可寫作者自己的字面量，最多 64 個，過同一道安全閘門）（`L§5.3`）；`text` 宿主的字面量過安全閘門 |
| `asset.image` | 隱蔽資料通道、隱私中繼資料、不當內容傳播 | 程式讀不到像素；重新編碼去 EXIF／GPS；分享出口過圖片審查（§2.8）；記憶體上限 `image_bytes` |
| 粒子、物理 | 記憶體與燃料 | 池容量靜態宣告、事前加收燃料；純函式無隱藏狀態 |
| `sfx.synth`、`haptic.pattern` | 擾人、聽力、耗電 | 參數值域、長度上限、8 聲部、−12 dBFS 限制器、限速；服從靜音、低耗電、減少動態效果（`C§9.4`） |
| 計時器 | 背景喚醒耗電 | 以 tick 計、暫停不走；`seconds` ≥ `time.dt`；最多 8 個 |
| `MSB1` 存檔 | 竄改、跨裝置搬運、隱私 | 本機金鑰 HMAC + schema 雜湊；不進任何分享物 |
| 多點手勢 | 打字推斷 | 只在畫布或非鍵盤宿主；量化 1 單位（`keyboard.canvas`）／4 單位（其他）；1000 ms 歸零；壓力只有 `keyboard.canvas` |
| `motion` | 指紋、按鍵推斷 | 預設關閉、逐喵罐開啟；只有低通量化重力向量；`typing_signals` 宿主永不授予；回到打字前停感測器（`C§7.5`） |

### 2.8 分享傳播閘門、雙層封鎖清單與被移除作品的宿主行為（規範）

本節約束所有宿主（`keyboard.*`、七個 `deco.*` 與 `kit`）在分享、封鎖同步與檢舉下架時的共同義務（伺服器端完整協定見網站倉庫 `docs/CONTENT_SAFETY.md`）：

1. **本機私用離線、對外傳播必審**：使用者在自己裝置上編寫或貼入純 `@meow` 原始碼自用時，宿主**不得**連網送審或上傳任何本機腳本雜湊。任何對外傳播途徑（產生 `MPS1-` 短分享碼、`MPTS1-` 簽章分享碼、簽章 `.meowcart` 或上架作品庫）**必須**先經伺服器審查全部字串、註解、內嵌圖片（重編碼剝除 EXIF）與多幀預覽光柵圖，取得 Ed25519 簽章之 `ShareEnvelopeV1` 後始得發出。
2. **雙層封鎖清單（`SR-08(b)`，`L§8.6` 第 9 點）**：
   - Core 對每個元件計算 `content_hash`（正規原始碼＋排序影像資產 SHA-256）與 `struct_hash`（抹除自訂識別字、數值與顏色常數，並將 `sprite` 的 `PIXELROW` 轉為透明／著色二值形狀遮罩後的 AST 雜湊；僅含調色盤而無 `sprite`／幾何圖層／著色器／`≥8` 個敘述之純 T0 主題不產出 `struct_hash`，以避免誤傷一般純色主題）。
   - **只有主 app** 在前景連網更新目錄或解析 `MPS1-` 短分享碼時順便拉取簽章封鎖清單（`GET /api/safety/blocklist?since=<seq>`），驗過 Ed25519 簽章與單調遞增 `seq` 後原子寫入 App Group 的 `blocklist.bin`。**鍵盤擴充套件、小工具、動態島、鎖定畫面與動態桌布擴充套件永不自行連網。**
3. **拒收、下架停用與平靜中文診斷**：
   - 匯入他人分享時，若伺服器回報已下架（`410 Gone`）、審核隔離中（`423 Locked`）、`ShareEnvelopeV1` 簽章無效（`E-PKG-003`），或命中本機 `blocklist.bin`（`E-SAF-007`），**必須**中止安裝，並由主 app 顯示 Core 提供的平靜繁體中文（台灣）訊息（「此分享已移除」「無法使用此作品」「此分享審核中」「分享碼無效」「無法建立分享」），**不得**向使用者露出英文錯誤、HTTP 狀態碼或閃退。
   - 先前已安裝的分享元件若在後續封鎖清單同步後命中撤銷或封鎖，宿主在下次載入或重烘時**必須**立即停用該元件、清除其 `save` 檔，並在鍵盤與系統介面上**靜默退回內建預設主題或上一個安全海報**（依 §2.6 第 5 點，絕不在鍵盤、小工具、動態島、鎖定畫面或桌布上繪製任何違規或診斷文字）；僅在主 app 元件管理頁標示停用並提供「移除」。
4. **一鍵檢舉與 iOS 紅線**：
   - 主 app 每個分享預覽與已安裝分享元件卡片**必須**提供「檢舉並移除」與「移除」。檢舉只傳送完整原始碼與可選 `share_id`，**永不附帶**打字紀錄、畫布輸入日誌（`MPLEvent`）或 `save` 資料（`L§8.6` 第 9 點、`L§15`），送出同時清除本機作品與 `save`。
   - **iOS 宿主絕對禁令**：Meowpuut iOS 與喵扮 iOS 的分享與檢舉介面**不得**出現任何外部網址、QR Code，或任何購買、加購、次數與網站字樣。

---

## 3. 宿主 API（簽名）

慣例照 `L§11.6`：命名空間.動詞、camelCase、幾何 → 顏色（形式參數統一命名為 `c`）→ 選項記錄、沒有狀態式修飾。呼叫一律使用位置引數加上最後可選的選項記錄字面量（不可傳入變數，不支援具名引數）。選項記錄每個欄位都可省略。

### 3.1 繪圖（能力 `draw`；只在 `view`）

這一節是 `draw.*`、`a11y`、`box.*` 的**唯一定義**；`CANVAS.md`、`AI_PROMPTS.md` 引用這裡。簽名裡的 `ref sprite`、`ref fn` 是名字參照（`L§5.3`）；`?` 表示可省略。

```
Fill     = {outline: num = 0, to: color, angle: num = 90deg, squircle: bool = false}
TextOpts = {size: num = 12, color: color = kit.ink,
            align: "left" | "center" | "right" = "left",
            baseline: "top" | "middle" | "alphabetic" = "alphabetic",
            weight: "regular" | "bold" = "regular"}
GradOpts = {angle: num = 90deg, shape: Outline = "rrect", r: num = 0,
            c2: color, t1: num = 0.5, outline: num = 0}
RadOpts  = {x: num, y: num, w: num, h: num, shape: Outline = "ellipse", r: num = 0}
SilOpts  = {r: num = 0, outline: num = 0, inset: bool = false, dash: num = 0, gap: num = 0}
ShadOpts = {shape: Outline = "squircle", r: num = 8, dx: num = 0, dy: num = 1,
            blur: num = 0, cutout: bool = false}
BackOpts = {shape: Outline = "squircle", r: num = 0, blur: num = 16, vivid: bool = false}
RunOpts  = {size: num = 12, color: color = kit.ink, halo: color,
            pixel: bool = false, weight: "regular" | "bold" = "regular"}
PixOpts  = {scale: num = 1, halo: color}
ShadeOpts = {shape: Outline = "squircle", r: num = 0, tint: color}
BezOpts  = {c2: vec2, width: num = 0}
AmbOpts  = {speed: num = 1, amp: num = 1, phase: num = 0}

draw.clear(c: color)
draw.rect(x, y, w, h, c: color, Fill?)
draw.rrect(x, y, w, h, r, c: color, Fill?)
draw.circle(cx, cy, r, c: color, Fill?)
draw.ellipse(cx, cy, rx, ry, c: color, Fill?)
draw.tri(x0, y0, x1, y1, x2, y2, c: color, Fill?)
draw.poly(points: [vec2; N], c: color, Fill?)                  // N <= 16，自動閉合
draw.line(x0, y0, x1, y1, c: color, {width: num = 1}?)
draw.arc(cx, cy, r, a0, a1, c: color, {width: num = 1}?)       // 只有線，沒有扇形填色
draw.bezier(p0: vec2, c1: vec2, p1: vec2, c: color, BezOpts?)  // MDL1 0x4A PATH_BEZIER（verb <= 64, pt <= 192）

draw.linearGrad(x, y, w, h, c0: color, c1: color, GradOpts?)   // MDL1 0x40 GRAD_LINEAR（stop 2..8）
draw.radialGrad(cx, cy, rx, ry, c0: color, c1: color, RadOpts?)// MDL1 0x41 GRAD_RADIAL（stop 2..6）
draw.silhouette(x, y, w, h, shape: Outline, c: color, SilOpts?)// MDL1 0x42 SILHOUETTE
draw.shadow(x, y, w, h, c: color, ShadOpts?)                   // MDL1 0x43 SHADOW_DROP
draw.backdrop(x, y, w, h, m: BackdropMat, c: color, BackOpts?) // MDL1 0x44 MATERIAL_BACKDROP（view <= 4；theme <= 64）

draw.text(t: text, x, y, TextOpts?)
draw.number(n: num, x, y, TextOpts?)                           // 四捨五入成整數；最多 6 位數
draw.textWidth(t: text, size) -> num                           // pure；三個重播器量出的寬度相同
draw.glyphRun(t: text, x, y, RunOpts?)                         // MDL1 0x45 GLYPH_RUN（計入字形與面積預算）
draw.pixelText(t: text, x, y, c: color, PixOpts?)              // MDL1 0x46 PIXEL_BITS（邊長 <= 64；計入字形與面積預算）

draw.sprite(s: ref sprite, cx, cy, {scale: num = 1, rot: num = 0, flipX: bool = false}?)
draw.cat(who: Cat, pose: Pose, cx, cy, size, {rot: num = 0, flipX: bool = false}?)
draw.icon(name: Icon, cx, cy, size, c: color)
draw.shade(x, y, w, h, f: ref fn)                              // 每個 view 最多 1 個；每個喵罐最多 4 個不同的 f
draw.shadeShape(x, y, w, h, f: ref fn, ShadeOpts?)             // MDL1 0x48 SHADE_RECT + 0x49 SHADER_DEF（<= 64 實例；畫布 VM <= 160）

draw.push()   draw.pop()                                       // 變換堆疊 <= 8
draw.translate(dx, dy)   draw.rotate(a)   draw.scale(sx, sy)   // 只能在 push 與 pop 之間
draw.alpha(a)   draw.clip(x, y, w, h)                          // 同上；裁切巢狀 <= 4
draw.blend(mode: BlendMode)                                    // MDL1 0x47 BLEND_MODE；push..pop 內；Live 畫布禁用
draw.ambient(kind: AmbientKind, AmbOpts?)                      // MDL1 0x51 ANIM_AMBIENT；push..pop 內（<= 32；BakeViews 禁用）
draw.clipRound(x, y, w, h, r)                                  // 圓角的裁切；同 draw.clip
draw.follow(what, {…}?)                                        // MDL1 0x5F POSE；只在 keyboard.theme；§3.1a
draw.legend(x, y, c)                                           // 這顆鍵自己的字；只在 view keycap；§3.1a

a11y(t: text, {value: num}?)                                   // 這個 view 的無障礙描述
box.w : num    box.h : num
```

- `outline > 0` 只畫外框（寬度是該值），不填色；`to` 給了就是從 `c` 到 `to` 的線性漸層，`angle` 是方向；`squircle: true` 在 `draw.rrect` 開啟連續超橢圓圓角（`RRECT` `flags` bit 2）。對應 `MDL1` 的 `flags`（`L§16.4`）。選項名是 `outline`（`CANVAS.md` 第 1 版用過 `stroke`，已統一）。
- L3a 擴充指令（`0x40..0x4A`、`0x51`）與宣告區塊降階（§5.10）共用同一套語法與預算：`draw.backdrop` 每個一般 `view` 最多 4 個（`keyboard.theme` 含鍵帽最多 64 個）；`draw.shade`／`draw.shadeShape` 每個元件最多 4 個不同的 `f`、最多 64 個 `SHADE_RECT` 實例；`draw.glyphRun`／`draw.pixelText` 計入宿主的 `glyphs` 與面積預算；`draw.blend` 在 `Live` 宿主（如 `keyboard.canvas`）報 `E-CAP-001` 以維持 §16.4a 閃爍安全；`draw.ambient` 在 `BakeViews` 宿主報 `E-CAP-001`（烘焙宿主只有 `LIVE_*` 會動）。
- 在授予 `text` 能力的宿主，`text` 型別的參數位置可以直接寫字串字面量（`draw.text("專注", …)`），字面量過安全閘門（`L§5.3` 第 3 條）。沒有 `text` 能力的宿主只能給 `fmt(...)`（數字模板）或 `L.*`，否則 `E-CAP-003`。
- `draw.translate`／`rotate`／`scale`／`alpha`／`clip`／`blend`／`ambient` **只能出現在 `draw.push()` 與對應的 `draw.pop()` 之間**，`pop` 時全部還原；在 `push` 之外使用是 `E-EFF-006`，`push`／`pop` 不成對是 `E-EFF-007`。第 1 版的本文允許在最外層使用，那等於「影響之後所有呼叫」的修飾，違反 `L§11.6` 第 2 條；已改成和 `CANVAS.md` 一致。
- `a11y` 每個 `view` 最多 1 次、≤ 48 個字形，計入字形預算與繪圖指令數（`L§16.4`）。`value` 讓螢幕閱讀器在文字後面唸一個數字，給寫不出帶字模板的宿主用（`a11y(L.battery, {value: 80})`）。
- 所有幾何參數在編碼時夾限（`L§16.4` 的表）：線寬與外框寬 0.25–32；文字 `size` 6–96（畫布 8–40）；圖示、貓、sprite 的邊長不超過 view 短邊的 2 倍；座標 ±4 倍的 view。
- 面積計費涵蓋所有會出像素的指令（`L§16.4`）。
- **擴充繪圖**：`draw.path`＋`path.*`、`draw.blend`、`draw.textBox`、`draw.textMetrics`、`draw.image`、`draw.particles` 的簽名與規則唯一定義在 `C§8.6`、`C§8.9`–`C§8.12`（`L§11.5`），所有有 `draw` 的宿主共用同一份；授予與上限照 §2.1 與 `L§17.3a`。這是本節「唯一定義」的唯一例外，為的是讓擴充繪圖的規範一處寫完。

### 3.1a 鍵盤皮膚自己畫按鍵（只在 `keyboard.theme`）

除了 `view backdrop`、`view overlay`，皮膚可以寫下面五個 `view`，每個都是選用：

| `view` | 畫在哪裡 | 座標 |
| --- | --- | --- |
| `keycap` | 每顆鍵一次，字的下面 | 整個鍵盤；這顆鍵是 `thisKey.x/y/w/h` |
| `popover` | 按住時浮起來的東西，大小由 `keycap { popup: … }` 給 | 整個鍵盤；浮起的框是 `thisKey.headX/headY/headW/headH`（`headW` 是 0：這顆鍵沒有） |
| `bar` | 候選列底下 | 自己的框 |
| `pill` | 選中的候選字底下 | 自己的框；換字時 Core 讓它滑過去（有 `legend: cells` 時直接跳過去） |
| `chevron` | 候選列右邊展開鍵的位置，代替 Core 畫的箭頭 | 整個鍵盤 |

- `thisKey.name` 說這顆鍵做什麼，不說它上面是什麼字：`"space"`、`"return"`、`"shift"`、`"shiftOn"`、`"capsLock"`、`"delete"`、`"home"`（F、J、九宮格中間、數字 5）、`"tab"`、`"tabOn"`、`"word"`、`"wordOn"`、`"panel"`（字躺在裡面的面板：展開的候選頁、九宮格左邊的拼音選單），其他都是 `"other"`。皮膚讀不到字，也讀不到打了什麼。`thisKey.hint` 說角落有沒有小字（九宮格的數字），不說是哪個字。
- `box.barX`、`box.barY`、`box.barW`、`box.barH`：候選列在鍵盤裡的位置。`box.typing`：候選列有字可選（確認鍵這時才是「確認」）；讀不到是什麼字、有幾個。皮膚用了 `"typing"` 時，候選列有字的期間 `on quiet` 不計時（人在選字，貓不會睡著）。
- `draw.shadow` 的 `inside: true` 是形狀的邊往裡面投的影子；`draw.path` 也有 `shadow`、`dx`、`dy`、`blur`、`inside`。`draw.path(…, {clip: true})` 不畫東西，目前的 `push` 範圍之後只看得到這條路徑裡面（會跟著範圍動、轉）。
- `draw.follow` 讓目前的 `push` 範圍跟著某件事動。第一個參數是：`"press"`（這顆鍵按下多少）、`"tap"`（同上，到算是按住為止）、`"hold"`（算是按住以後）、`"lift"`（`delay`、`enter`、`leave` 毫秒，自己的進場和退場）、`"typing"`（候選列有沒有字可選：0 到 1 用 `enter` 毫秒、回來用 `leave` 毫秒，中途反悔就從當時的位置折返；不需要鍵，在 `backdrop`、`overlay` 也能用，同樣讀不到字）、`"near"`（離 `pivot` 最近的那根手指有多近，`reach` pt 的地方退到約三分之一，不寫是 130，用同一組 `delay`、`enter`、`leave`；刪除鍵不算。可以放在 `overlay`，例如讓貓被旁邊的鍵照亮）、`"part"`（`rigs` 裡一隻貓的一個零件；第二隻貓寫 `puppet: 1`）。`alpha`、`from`、`to` 是靜止和按到底時的不透明度和大小，`over` 是彈過頭時多出的大小，`shift` 是按到底時的位移，`pivot` 是中心，`finger` 是中心跟著手指左右移動的範圍。`part` 用 `turn`、`rise`、`slide`、`swell`、`widen`（轉、往上、往右、變高、變寬；`vec2(軌道編號, 每單位多少)`）、`state`，以及 `by: 軌道編號, within: vec2(起, 訖)`（軌道在這個範圍裡才看得到）。數學全部在 Core（`MDL1.md` §3.9），手機不重算。
- `draw.follow("down" | "up" | "again", {at: vec2(起, 迄), shift, alpha: vec2(平時, 這段時間)})`：一格一格跳、不補間的按鍵動作。時間分別從手指按下、手指離開、還沒回到原位又被按（或按住重複）算起；只寫起點就一直到那個階段結束。只在 `view keycap`。
- `draw.follow("count", {div, turns, add, mask | state, at: vec2(起, 迄)})`：依選過幾次字決定要不要顯示。`((次數 + add) / div) % turns` 落在 `mask`（位元）或 `state` 時顯示，`at` 是離上次選字多久以內。次數只存在鍵盤的記憶體裡，皮膚收起來就歸零；從網路匯入的皮膚不能用（`E-SAF-001`）。
- **一隻貓有好幾張身體圖**（坐著、趴著、被帶起來）：一條軌道從 0 到 1 代表「換到哪裡」，坐著的零件寫 `within: vec2(-1, 0.5)`，趴著的寫 `within: vec2(0.5, 2)`，過一半時一次換掉。脖子和手用同一條軌道的 `slide`、`rise`、`turn`、`widen` 補上兩張圖之間的差距，換圖那一刻就接得上。
- **`rigs` 裡的幾行**：`puppet channels …` 最多 12 條軌道（`puppet next` 之後再寫一次，就是從空白開始的另一種 puppet；不寫就沿用前一隻的動作），一個皮膚最多八個 puppet（氣球這種不是貓的東西也可以用一個）。`puppet spring 軌道 k c` 讓這條軌道變成彈簧：`clip` 裡寫在上面的數字是推一把的速度（每秒幾單位），不是位置；打得再快也不會越推越高，停下來就是剛好停在原位。`on quiet 毫秒 從 到 [clip]` 換過去時可以放一段動作；`on key 到 clip [clip] [within 毫秒]` 的 `within` 是這次換姿勢要多久（睡著慢、醒來快）。
- **繩子**（緞帶、吊飾的線）：一個皮膚最多四條，編號 0 到 3，物理在 Core。在要綁的東西的 `push` 範圍裡寫 `draw.follow("knot", {rope: 0, end: 0, pivot: vec2(x, y)})` 打一個結（`end` 是 0 或 1），那個東西怎麼動，結就跟到哪裡；同一隻手畫在兩個姿勢裡就各打一個結，看得到的那個算數，兩隻手都看不到時繩子也不畫。繩子本身切成 `of` 段，每段一個 `push`，寫 `draw.follow("rope", {rope: 0, piece: i, of: 18, slack: 繩長, floor: 擱著的高度})`，再把 (0, 0) 到 (1, 0) 這條線當成那一段來畫，寬度照平常的 pt。`weight` 是往下拉的力（pt/s²，0 到 4000，不寫是 420，像緞帶；鏈子寫大一點，0 就是不往下垂），`swing` 是晃動剩一半要多久（毫秒，10 到 5000，不寫是 125）。`tight: vec2(puppet, 軌道)`：軌道到 1 時沒有餘長，繩子是直的。繩子完全停住以後不再要下一格，等某個結動了才醒。
- 按鍵的那四種 `draw.follow` 還可以轉：`turn: vec2(靜止, 按到底)` 是弧度，繞著 `pivot`；給了 `hinge: vec2(左端 x, 右端 x)` 就改成繞離手指遠的那一端，手指那一端掀起來（`turn` 照右端寫，繞左端時 Core 自己反過來）。`flip: 1` 是會翻面的東西的正面，`flip: -1` 是背面，同一個時刻只看得到一面。一顆鍵可以開好幾個 `push`，每片各用各的 `draw.follow`，所以剪成兩半的鍵就是兩個裁切過的範圍往兩邊轉。
- `draw.legend(x, y, c)` 把這顆鍵的字（或圖示）放在 `x`、`y`，大小和字重照皮膚的設定，一次畫一份。字會跟著它所在的範圍動，所以紙片轉，字就跟著轉。皮膚只能說放在哪裡，讀不到是什麼字：view 裡存的是一個記號，Core 在接上清單時才換成字（`Encoder::append_view`）。用了它，Core 就不再另外畫這顆鍵的字；角落的小字照舊由 Core 畫，留在原位。
- `draw.follow("picks", {state: 第幾個, shift, turn, pivot, delay, enter})`：每選一個詞多出一樣東西，從 `shift` 那麼遠、`turn` 的第一個角度落到原位、第二個角度，最多 5 樣；換行時全部清掉。次數只放在記憶體裡的 `Scene`，皮膚的程式讀不到；密碼欄不顯示也不計；匯入的皮膚用了就拒收（`E-SAF-001`）。
- `legend: plate 0% 0% 125% 0.09`：選中的字底下那塊（`view pill`）滑過去時拉長、壓扁多少，第一次出現時從多大、轉幾弧度蓋上去。沒寫就是 `22% 12% 100% 0`。
- `popup: head … rise 12`：浮起來的東西出現時往上升這麼多點。`view popover` 在哪顆鍵什麼都不畫，那顆鍵按住就什麼都不浮起（字也不畫）。
- 會讀 `clock.*`、`date.*` 的皮膚，鍵盤每分鐘重畫一次，時間由鍵盤給（`mkd_set_moment`）；同樣的時間一定畫出同一張圖。打包時用 24 個整點各檢查一次對比和閃爍（`check_day`）。

### 3.1b 整格的鍵盤（皮膚包 manifest 的 `mew.cells`）

像素畫放在不是整數像素的位置會糊，所以皮膚包可以要求整個鍵盤以「格」排版：一格是整數個螢幕像素，候選列、每顆鍵、展開的候選頁都落在格上。規格是 manifest 裡的一個物件（≤ 2 KiB），手機原樣交給 Core（`mkd_cells_lay`，JNI `mkdCellsLay`），連同畫面大小、安全邊界和這一頁的鍵；Core 回答一格幾點、候選列、每顆鍵的框和觸控範圍、展開頁的面板、詞格和旁邊四顆鍵。手機再用主題宣告的數字參數 `cell` 把一格的大小告訴 Mew。規格不合理時回 −1，手機用自己的排法。字寬用 `mkd_cells_word` 問，單位是格。

| 欄位 | 意思 |
| --- | --- |
| `size` | 一格幾點：直向、橫向、平板；向下取到整數像素 |
| `across` | 至少要排得下幾格寬；不夠就把格縮小 |
| `margin` | 左右各留幾格 |
| `screens` | 上半部的高度 `h`、候選列 `glass`（左、上、右、高）、每列鍵至少幾格 `row`；取第一個放得下的 |
| `gaps` | 鍵距：手機、橫向、平板，各兩個，取鍵比較寬的 |
| `between` | `[列高, 間隔]`：列高到多少時，鍵下面留幾格 |
| `tallest` | 鍵帽最高幾格 |
| `wide`、`small`、`confirm` | Shift／刪除、最後一列的小鍵、換行鍵相對一欄的寬度 |
| `nine` | 九宮格與數字鍵盤：總寬、鍵距、欄寬比例 |
| `page` | 展開的候選頁：旁邊的鍵寬、詞格寬、分頁列高、列高 |
**沒打字時的候選列。** 皮膚包的 `manifest.json` 寫 `"mew": {…, "idleRow": false}`，候選列沒有字可選時就不放快捷標點和輸入法名稱，整列留給 `view bar` 畫；展開鍵還在。不寫等於 `true`。

### 3.2 自我更新的元件（能力 `draw`；只在 `BakeViews` 宿主）

對應 `MDL1` 的 `LIVE_*` 指令（`L§16.4`）。這三個是烘焙宿主裡**唯一**不靠重新烘焙就會動的東西。

```
draw.clock(x, y, {size, color, align, baseline, weight,
                  format: "hm" | "h" | "m" | "weekday" | "monthDay" = "hm"}?)
draw.timer(x, y, {until: num, size, color, align, baseline, weight}?)
draw.progress(x, y, w, h, c: color, {from: num, until: num}?)
```

- `until`、`from` 只接受 `session.startedAt`、`session.endsAt`，或 `clock.at(hour, minute)`（§3.5）。型別是 `num`，值是不透明的時間戳；拿來做算術是允許的，但結果只有傳回這三個函式才有意義。
- 在 `Live` 宿主使用這三個函式是 `E-CAP-001`（那裡每格都重畫，直接用 `clock.*` 與 `draw.number` 就好）。
- **在烘焙宿主顯示「現在幾點」只能用 `draw.clock`。** 用 `clock.hour`／`clock.minute` 拼出來的時間在兩個時間軸項目之間不會前進，最多會錯一整個 `refresh` 的長度。
- `draw.clock` 的時間格式（12／24 小時制）跟隨系統設定，腳本不能指定。

### 3.3 封閉列舉

這是全部宿主共用的**唯一一張表**。寫錯是 `E-TYP-006`，訊息列出全部合法值。每個值的美術還沒畫；表先定下名字，讓範例與提示模板可以檢查。

```
Cat  = "mimimo" | "momo"
Pose = "sit" | "walk" | "run" | "sleep" | "loaf" | "stretch" | "blink"
     | "puff" | "glide" | "tumble" | "cheer" | "sad" | "peek"
Icon = "phone" | "mail" | "camera" | "music" | "map" | "clock" | "calendar" | "photos"
     | "settings" | "browser" | "messages" | "notes" | "weather" | "wallet" | "files"
     | "video" | "game" | "book" | "paw" | "fish" | "heart" | "star" | "moon" | "sun"
     | "bolt" | "leaf" | "cloud" | "drop" | "zzz" | "note" | "flag"
Sound  = "pop" | "chime" | "thud" | "drip" | "tock"            // 定義在 CANVAS.md §9.2
Haptic = "light" | "medium" | "heavy"                          // 同上
Outline     = "rect" | "rrect" | "squircle" | "stepped" | "chamfer" | "wave" | "cloud"
BackdropMat = "glass" | "frosted" | "enamel" | "acrylic" | "holographic"
BlendMode   = "normal" | "clear" | "add" | "erase" | "multiply" | "screen" | "overlay"
            | "darken" | "lighten" | "dodge" | "burn" | "hardLight" | "softLight"
            | "difference" | "exclusion" | "mask"            // 0–15，名稱與公式見 CANVAS.md §8.6；4–15 需 MDL1 v2
AmbientKind = "breathe" | "drift" | "pulse" | "spin"
```

- `Pose` 13 個、`Icon` 31 個。第 1 版的 `CANVAS.md` 另有 `"nap"`（併入 `"sleep"`）和 `"tumble"`、`"drop"`（已加進這張表）。
- 一個封閉列舉的**子集**可以傳給接受該列舉的參數（`L§5.3` 第 2 條）。例如 `state.mood: "walk" | "sit" | "sleep"` 可以直接當 `Pose` 傳。
- 圖示是第一方繪製的線條圖，不得使用 Apple emoji 或仿 SF Symbols 的造型。

### 3.4 片語表 `L.*`（所有有 `draw` 的宿主；型別 `text`）

封閉、已在地化（繁中／英／日，依 `device.locale`），每個不超過 12 個字形。給沒有 `text` 能力的宿主顯示詞語，也給 `a11y` 用。這是唯一一張表：

| 名稱 | 繁中 | 名稱 | 繁中 |
| --- | --- | --- | --- |
| `L.ready` | 準備 | `L.new` | 新紀錄 |
| `L.tapToStart` | 點一下開始 | `L.playAnyKey` | 隨便彈一顆 |
| `L.tapToRetry` | 再點一下重來 | `L.drawHere` | 用手指畫畫看 |
| `L.go` | 開始 | `L.battery` | 電量 |
| `L.paused` | 暫停中 | `L.charging` | 充電中 |
| `L.gameOver` | 結束了 | `L.focus` | 專注 |
| `L.win` | 過關 | `L.rest` | 休息 |
| `L.score` | 分數 | `L.done` | 完成 |
| `L.best` | 最佳 | `L.today` | 今天 |
| `L.level` | 關卡 | `L.cat` | 小貓 |

**在地化。** `L.*` 是三語的。自由文字字面量（只有烘焙的 `deco.*` 宿主有）**不會**自動翻譯：作者寫什麼就顯示什麼。要支援多語就用 `L.*`，或自己依 `device.locale` 分支。第 1 版的範例把英文寫死在使用者看得到的地方（`"Focus"`、`"battery {} percent"`），已改成 `L.*`。

### 3.5 資料來源

| 名稱 | 型別 | 值域 | 宿主 |
| --- | --- | --- | --- |
| `clock.hour` | `num` | 0–23 | `deco.*`、`keyboard.canvas` |
| `clock.minute` | `num` | 0–59 | 同上 |
| `clock.dayFrac` | `num` | [0, 1)，一天中的比例 | 同上、`keyboard.theme` |
| `clock.at(hour, minute)` | `num` | 當天該時刻的不透明時間戳；只給 §3.2 用 | `BakeViews` 宿主 |
| `date.year`、`date.month`、`date.day` | `num` | 月 1–12、日 1–31 | `deco.*`、`keyboard.canvas`、`keyboard.theme` |
| `date.span(year, month, day, toYear, toMonth, toDay)` | `num` | 今天在兩個日子（都從零點算起）之間走了多少：第一天以前是 0，第二天起是 1 | `keyboard.theme` |
| `date.weekday` | `num` | 1–7，1 是星期一 | 同上 |
| `date.dayOfYear` | `num` | 1–366 | 同上 |
| `battery.level` | `num` | 0–1，5% 一階 | `deco.*` |
| `battery.charging` | `bool` | | `deco.*` |
| `session.state` | `cart.states` 構成的封閉列舉 | | `deco.island` |
| `session.step` | `num` | 0 到 `session.steps - 1` | `deco.island` |
| `session.steps` | `num` | **宿主常數**，等於 `cart.steps`；可當迴圈上界（`L§6.3`） | `deco.island` |
| `session.kind` | `"focus" \| "countdown" \| "charge" \| "outing"` | 等於 `cart.session` | `deco.island` |
| `session.startedAt`、`session.endsAt` | `num` | 不透明時間戳 | `deco.island` |
| `session.minutes` | `num` | 計畫長度，1–480 | `deco.island` |

- 這些值在進入 view 或處理器時拍快照（`L§6.1`）。在 `Live` 宿主，`clock`／`date`／`battery` 是被記錄的輸入事件（`L§15`），值改變時由宿主送入。
- `draw.number` 與 `fmt` 的每個佔位符最多印 6 位數；每個 view 的數字字形 ≤ 32（`L§7` 第 13 步）。
- 8.0 沒有天氣、步數、音樂、位置、通知、行事曆內容。
- `battery.level` 量化到 5% 是語言規定（`L§8.2`）。附帶好處：電量的指紋辨識價值降低，烘焙快取的命中率提高。

### 3.6 輸入

**`keyboard.canvas`：定義在 `C§6`、`C§7`，這裡只列名字。**

```
on press(p)   on release(p)        // p: {index, row, col, id, x, y, held}
on touch(t)                        // t: {id, phase: "down" | "move" | "up" | "cancel", x, y}
pad.count  pad.rows                // 宿主常數
pad.cols(row)  pad.rect(i)  pad.center(i)  pad.row(i)  pad.col(i)  pad.index(row, col)  pad.at(x, y)
pad.down(i)  pad.held(i)  pad.anyDown
touch.count  touch.down(id)  touch.pos(id)  touch.delta(id)  touch.pinch  touch.rotate  touch.swipe   // 手勢 C§7.3
motion.available  motion.gravity  motion.tilt                                         // 選擇性傾斜 C§7.5
```

最多 5 根手指；座標量化到 1 單位（`keyboard.canvas`）／4 單位（其他宿主）；每格最多 8 個事件；`touch.force`／`touch.hasForce` 只有 `keyboard.canvas`（`MPLVmEnv` 尾段，`struct_size` 舊值＝4 指、無壓力）。第 1 版的本文寫的是「只追蹤第一根手指、`p` 只有 `index`／`col`／`row`、只有 `pad.count` 與 `pad.down`」，已改成和 `CANVAS.md` 一致。

**`deco.pet`（只有 Android）：** `on touch(t)`，`t.id` 永遠是 0、`t.phase` 永遠是 `"down"`，`t.x`／`t.y` 是寵物帶內的座標（量化到 4 單位）。沒有 `pad.*`、沒有 `touch.*` 輪詢。細節在 §14.3。

### 3.7 儲存、音效、觸覺

```
save.<欄位>                                            // save { } 宣告，結構化 MSB1：<= 32 欄位、<= 256 格（L§16.5a、C§10）
sfx.play(name: Sound, {gain: 1})                       // 只有 keyboard.canvas；定義在 C§9.2
sfx.note(degree, {scale, voice, octave, gain})         // 同上
haptic.tap(strength: Haptic)                           // 同上
sfx.synth(patch: Synth, {pitch, gain})                 // keyboard.canvas 與 web.playground；C§9.2
haptic.pattern(segs)                                   // 同上
timer.after(tag, s)  timer.every(tag, s)  timer.cancel(tag)  timer.clear()   // 有 time 的宿主；L§6.7
```

- `save` 授予 `keyboard.canvas`、`deco.wallpaper`／`charge`／`pet` 與 `web.playground`（存在瀏覽器的 IndexedDB，金鑰不可匯出，`L§16.5a`）。以元件的內容雜湊為鍵，只存在執行它的那個行程的容器裡，不進分享碼、海報、檢舉附件；移除或檢舉元件時刪除。
- `sfx`、`haptic` 的速率上限、靜音規則、音色組合上限都在 `C§9`。iOS 上音效需要「完整取用」；沒有權限時靜默無作用，程式必須照常可玩。

---

## 4. 烘焙模型

這一節說明一個有時間與資料輸入的程式，怎麼變成 WidgetKit 時間軸或 Live Activity 的狀態序列。

### 4.1 平台給的硬限制

| 限制 | 值 | 出處 |
| --- | --- | --- |
| 小工具與 Live Activity 的 view 在繪製時不能跑程式 | 「the system can't run your code or update data bindings at the time it renders」 | 平台文件 |
| 小工具重新載入預算 | 每個實例每天約 40–70 次，約每 15–60 分鐘一次 | 平台文件 |
| 時間軸項目間隔 | 至少約 5 分鐘 | 平台文件 |
| 小工具與 Live Activity 動畫 | 只在內容改變時發生，最長 2 秒 | 平台文件 |
| Live Activity 資料 | 靜態 + 動態合計 ≤ 4 KB | 平台文件 |
| Live Activity 時長 | 最長 8 小時；鎖定畫面可再留 4 小時 | 平台文件 |
| Live Activity 不能連網、不能取位置 | 各自在沙箱裡 | 平台文件 |
| Live Activity 圖片 | 不得大於該呈現位置的尺寸，否則可能啟動失敗 | 平台文件 |
| 動態島背景 | 永遠是不透明的黑；只能改 `keylineTint` 和內容顏色 | 平台文件 |
| Live Activity 高度 | 超過 160 pt 可能被截掉 | 平台文件 |
| 小工具擴充套件記憶體 | 約 30 MB，只有論壇的當機紀錄 | **未驗證** |
| Android 小工具 | 沒有 Canvas、沒有著色器；點陣圖總量 ≤ 6 × 螢幕寬 × 高位元組 | 平台文件 |
| Android 小工具更新 | `updatePeriodMillis` ≥ 30 分鐘；WorkManager 約 15 分鐘 | 平台文件 |

### 4.2 管線

```
program.meow ──檢查──► T1 位元組碼（只在 app 端）
                          │
   烘焙軸的每一個點 ──────┤   MPLEnv { kit（已解析）, 外觀, box, 資料快照, 時刻 }
                          ▼
                    mpl_vm_view() ──► MDL1 繪圖清單（含 LIVE_* 佔位）
                          │
          ┌───────────────┴────────────────┐
          ▼                                ▼
   views/*.mdl（首選）              views/*.png（點陣圖後備）
          │                                │
          └────── App Group ───────────────┘
                          ▼
        小工具／Live Activity 擴充套件：只有重播器，沒有 VM
```

- 烘焙在**主 app 行程**裡做（`L§8.4(b)`）。擴充套件不連結 VM。
- 繪圖清單能否在 WidgetKit／Live Activity 內用 SwiftUI `Canvas` 重播是「未驗證」（`L§8.4`）。在 L3 的實機驗證之前，兩條路都要寫：重播器優先，失敗就用 Rust 軟體光柵器烘的 PNG。PNG 路徑下，`LIVE_*` 指令由擴充套件疊一層原生 `Text`／`ProgressView` 在烘好的圖上。
- Live Activity 讀 App Group 裡的檔案是否穩定可行同樣是「未驗證」（平台文件只說圖片不得大於呈現尺寸）。

### 4.3 烘焙軸

每個 `BakeViews` 宿主宣告一組有限的軸；烘焙器對軸的笛卡兒積各呼叫一次 `view`。

| 宿主 | 軸 | 最壞情況的清單數 |
| --- | --- | --- |
| `deco.widget` | 每天的項目（≤ 48）× 天數（F2／F3 是 7 天，§4.4）× 尺寸（≤ 3）× 外觀（亮、暗），去重後 ≤ 672 | 一天 288；上限 672 |
| `deco.lock` | 每天的項目（≤ 24）× 天數（同上）× 尺寸（≤ 2），去重後 ≤ 672 | 一天 48；上限 336 |
| `deco.island` | 狀態（≤ 6）× 步數（≤ 8）× 呈現（6：見 §9.2）× 外觀（只有 `lock` 呈現分亮暗） | 48 × 7 = 336 |
| `deco.icon` | `glyph` 參數的每個值（≤ 32）× 外觀（亮、暗）× 單色版 | 96 |
| 降級烘焙（§4.7） | 序列（≤ 8）× 外觀 | 16 |

- 強調色模式（iOS 的 tinted／clear 主畫面）與鎖定畫面的 vibrant 模式**不另外烘**：重播器改用每個指令的 alpha 和明度畫成單色（§8.8）。這樣省一半的檔案，代價是作者無法分別設計；品質「未驗證」。
- 檔名（綁定）：`views/<view>.<軸>.<外觀>.mdl`。
  - 小工具：`views/small.e07.l.mdl`（第 7 個項目、亮色）。
  - 動態島：`views/expanded.s2-3.d.mdl`（第 2 個狀態、第 3 步）；窄版的 minimal 是 `views/minimal28.s2-3.d.mdl`。
  - 圖示：`views/icon.mail.l.mdl`、`views/icon.mail.m.mdl`（單色）。
  - 序列：`views/frame.e03.l.mdl`。
- 烘焙索引：`views/index.json`，內容是烘焙時間、kit 雜湊、新鮮度類別（§4.4）、每個項目的時刻。它列在 `integrity.json` 裡。

### 4.4 新鮮度類別（推斷）

檢查器看 view 用了哪些資料命名空間，把元件歸到一類。這決定一次烘焙能用多久。

| 類別 | 條件 | 烘什麼 | 有效期 |
| --- | --- | --- | --- |
| **F0 靜止** | 不讀 `clock`／`date`／`battery` | 1 個項目 | 直到 kit 或外觀改變 |
| **F1 日循環** | 只讀 `clock.*` | 一整天的項目，依一天中的時刻索引 | **無限期**：擴充套件每天重用同一組 |
| **F2 日期** | 讀了 `date.*` | **從今天起 7 天**，每天一組項目。日期與時鐘是可以預先知道的，所以跨午夜的項目現在就能烘 | 7 天；之後需要 app 重烘 |
| **F3 快照** | 讀了 `battery.*` | 同 F2，電量用烘焙當下的值 | 同 F2；兩次烘焙之間**電量是舊的**（這一點預烘解決不了） |

- F1 的項目數 = `24 小時 ÷ refresh`，上限 48。所以 F1 元件的 `refresh` 會被夾到 ≥ `30min`（48 × 30 分鐘 = 24 小時），並給資訊訊息。
- **F2／F3 的涵蓋時間是 7 天。** 第 1 版只烘到「項目用完或午夜」，結果是日期小工具在使用者不開 app 的隔天就顯示昨天的日期，而這個資料明明是可預測的。現在的做法：
  - 只讀 `date.*`、不讀 `clock.*` 的 view（最常見的日期小工具）：每天 1 個項目，7 天共 7 份清單。
  - 同時讀 `clock.*` 與 `date.*`：每天 `24 小時 ÷ refresh` 個項目 × 7 天。相同內容的清單依位元組雜湊去重（`views/index.json` 把「第幾天、第幾個項目」對到檔名），所以一天裡只有幾個時段不同的 view 不會真的產生 336 份。
  - 去重後仍超過 672 份清單或 `views/` 的 2 MiB：烘焙器先把 `refresh` 提高一級，再把天數從 7 降到 3，並在 Studio 顯示實際的涵蓋時間。
  - app 每次被打開或在背景被喚醒時，把視窗往後補到「從今天起 7 天」。
- **L3a 的出口條件：一個日期小工具在不打開 app 的情況下連續 7 天顯示正確的日期**（`L§19`）。7 天之後仍然需要 app 被喚醒一次；要完全消掉這個限制，得把 VM 連結進小工具擴充套件。
- 用 `draw.clock` 顯示時間**不會**把元件推到 F1：它是系統自我更新的，不需要項目。這是寫時鐘小工具的正確方式；`LANGUAGE.md` 範例 C 與提示模板的旗艦範例第 1 版都寫錯了，已改。
- 類別寫進 `views/index.json`，也顯示在 Studio：「這個小工具的電量大約每 30 分鐘更新一次，而且要等喵撲在背景被喚醒」。

### 4.5 WidgetKit 時間軸怎麼組

1. 系統呼叫擴充套件的 `getTimeline`。擴充套件讀 `views/index.json`。
2. 依類別產生項目：F0 給 1 個；F1 把一天的項目對到今天的日期；F2／F3 取尚未過期的項目（最多到今天結束；跨日的由下一次 `getTimeline` 接續，仍然不需要 app）。
3. 每個項目帶一個清單檔名（或 PNG 檔名）。SwiftUI view 就是「重播這個檔」。
4. 重新載入策略：`.after(這一批最後一個項目的時刻)`。F1、F2、F3 都是大約每天一到數次，由擴充套件自己從 `views/` 取下一批，不需要 app。

預算核對（平台數字見 §4.1）：

| `refresh` | 每次重新載入涵蓋 | 每天重新載入次數 | 對照預算 40–70 次／天 |
| --- | --- | --- | --- |
| `5min` | 48 × 5 分 = 4 小時 | 6 | 遠低於 |
| `15min` | 12 小時 | 2 | 遠低於 |
| `30min` | 24 小時 | 1 | 遠低於 |
| `60min` 以上 | ≥ 24 小時 | 1 | 遠低於 |

所以**瓶頸不是系統的重新載入預算，而是「app 有沒有機會重烘」**：

- 預烘的 7 天用完後，擴充套件沒有 VM，無法自己產生新的。它繼續顯示最後一個項目，並在 `index.json` 的視角把它當成過期。
- 重烘的時機：使用者打開 app；kit 或外觀改變；背景重新整理（`BGAppRefreshTask`）。系統給背景任務多少時間沒有文件上的硬數字：開發者論壇上 Apple 工程師的說法是「一般以 30 秒為準」，也有幾秒就過期的回報（未驗證）。
- 過期時的顯示：`LIVE_*` 元件照常運作（時鐘仍然準）；其他內容停在最後一格。Studio 在安裝前就說明這件事。宿主**不**在小工具上疊「已過期」的文字（§2.6 第 5 點）。

**烘焙是可續傳的工作佇列（規範，`L§17.4`）。** 最壞情況的小工具一次完整烘焙是幾百份清單，背景任務的時間裝不下，所以：

1. 佇列依「最近要顯示的先烘」排序：目前使用者實際加到主畫面的尺寸與目前的外觀、今天剩下的項目排最前面；另一種外觀與之後幾天排後面。
2. 一個切片最多 20 000 000 燃料，而且最多 10 秒牆上時間；到了就把已完成的清單與進度原子地寫進 `views/`，下次接著烘。
3. kit 或外觀改變時，舊的清單在新的烘好之前繼續使用（寧可顏色暫時是舊的，也不要空白）。
4. 一套佈景最多 16 個元件；kit 改變時它們排進同一個佇列，不並行。

`refresh` 低於 5 分鐘不提供，因為平台建議項目至少隔約 5 分鐘。

### 4.6 Live Activity 的狀態序列怎麼組

問題：狀態改變時 app 通常不在執行，而 Live Activity 的 view 在繪製時不能跑程式。所以**矩陣在工作階段開始時一次烘完**（`L§8.4(b)`）。

**開始時**（app 在前景，或由 `LiveActivityIntent` 在背景啟動）：

1. 使用者在 app 裡選元件、設長度（1–480 分鐘）。
2. 烘焙器對 `states × steps × 呈現 × 外觀` 各呼叫一次 `view`，寫進 App Group。最壞是 336 份、約 2 千萬燃料（`L§17.4`）。**先烘「目前的狀態與步數」的 7 份，烘完就可以 `Activity.request`**；其餘在 app 還在前景時接著烘。之後切到還沒烘好的狀態時，該呈現退回宿主的預設樣式（貓 + 計時文字），不會卡住。
3. `Activity.request`，內容見下表。

**4 KB 的用法。** 繪圖清單不進 payload，只放索引：

| 欄位 | 位置 | 大小 |
| --- | --- | --- |
| 元件 id（`shared_` + 8 個 hex） | attributes（靜態） | 15 位元組 |
| 烘焙修訂號、kit 雜湊 | attributes | 8 位元組 |
| `session.kind` | attributes | 1 位元組 |
| 狀態索引、步數 | content state（動態） | 2 位元組 |
| `startedAt`、`endsAt` | content state | 16 位元組 |
| 無障礙描述（目前狀態的 `a11y` 文字，≤ 24 字元 × 3 語系） | content state | ≤ 300 位元組 |

編成 JSON 後估計 < 600 位元組（未驗證），離 4 KB 很遠。**矩陣的大小不受 4 KB 限制，受的是 `views/` 的上限（§2.5）和圖片尺寸規則。**

**執行中**，三種東西會變：

| 會變的東西 | 靠什麼 | 需要 app 執行嗎 |
| --- | --- | --- |
| 倒數、經過時間、進度條 | `draw.timer`／`draw.progress` → 系統自我更新的 `Text`／`ProgressView`（`ProgressView(timerInterval:)` 的可用性「未驗證」） | 不需要 |
| `session.step`、`session.state` | `activity.update` 換一組索引，view 改讀另一個清單 | **需要** |
| 結束 | `activity.end`；或系統在 8 小時強制結束 | 需要（或等系統） |

app 取得執行時間的管道：使用者回到 app；捷徑／控制中心控制項／動作按鈕觸發的 `LiveActivityIntent`；背景任務。**沒有本機排程的內容更新**，而推播需要伺服器，這個產品是離線的，所以不用。

因此 8.0 的設計規則：

- **隨時間連續變化的東西，一律用 `draw.timer`／`draw.progress` 畫。** 不要用 `session.step` 模擬進度。
- **`session.step` 是「使用者推進的階段」**：番茄鐘的第幾輪、散步的第幾站。它在使用者做了某件事（按捷徑、回到 app）時才前進。
- **到 `endsAt` 之後**：倒數顯示 0:00；app 下次取得執行時間時結束活動。宿主把 `staleDate` 設成 `endsAt`，讓系統把活動標成過期（`staleDate` 的實際呈現「未驗證」）。
- 狀態切換時的轉場由宿主選（淡入淡出，≤ 2 秒），腳本不能控制。

**8 小時。** `session.minutes` 上限 480。宿主不會在結束後自動重開一個新的活動：Apple 沒有說可不可以，而 HIG 要求活動有明確的開始與結束。

### 4.7 降級烘焙與海報序列

`deco.wallpaper`／`charge`／`pet` 是 T2 程式，但 iOS 沒有能即時執行它們的系統介面。照 `L§8.5`：

1. 在主 app 建立 VM，種子 = `FNV-1a64(正規原始碼)`。分享預覽用的那一張用規範的海報環境（`L§8.5`）；要放進使用者佈景的那一份用使用者的 kit 與外觀。`save` 一律是預設值。
2. 跑 `on start`，再跑 `cart.poster` 格（預設 0，最多 300），期間沒有輸入。
3. 呼叫 `view`，存成 `poster.mdl`。

本文新增一個小擴充：**海報序列**。`cart.entries: N`（1–8）時，烘焙器在這 `poster` 格裡等距取 N 個時刻各呼叫一次 `view`，存成 `views/frame.e00…`。用途：把桌寵放進小工具時，一天裡換 N 個姿勢；充電動畫在動態島上有幾個階段。這仍然是 `L§8.5` 的機制（同一個 VM、同一個種子、沒有輸入），只是多拍幾張。

燃料：`start` 100 000 + `tick` 30 000 × `poster` 格 + `view` 40 000 × N（`L§17.3` 的降級列）。最壞是 100 000 + 9 000 000 + 320 000，以每秒 2000 萬單位估算不到半秒（未驗證）。

### 4.8 快取鍵

一份烘焙的鍵是：

```
(正規原始碼雜湊, 語言版本, 成本表版本, kit 雜湊, params 值, 外觀, box 尺寸, 資料快照, 時刻)
```

任何一項改變才重烘。kit 改了，所有 `BakeViews` 元件都要重烘；改一個元件，不影響其他元件的快取（§15）。

---

## 5. `keyboard.theme`：靜態主題

### 5.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `keyboard.theme`／`theme`、`keyboard`（檔頭省略 `for` 時的預設） |
| 最高層級 | T1 |
| 執行方式 | `BakeTheme` |
| 能力 | `kit`、`device`、`draw`、`cats` |
| 事件／view | 無／可選 `view backdrop`、`view overlay`（T1） |
| `cart` 鍵 | `needs`、`poster`（整個 `cart` 區塊可以省略） |
| 座標空間 | `box.w` × `box.h`（鍵盤邏輯點尺寸；僅在選用 `view` 時使用） |
| `typing_signals` | **是**（因為 §6 的著色器輸入；維持 `L§8.1` 無 `save`/`pads`/`touch`/`sfx`/`haptic`） |

### 5.2 執行方式

`meowpuut-script` 前端對 `@meow 8.0 for keyboard.theme` 執行檢查、常數摺疊、宣告區塊展開與可選的 T1 `view backdrop`／`view overlay` 求值，直接從 Mew 前端降階至 `meowpuut_script::drawlist`（搭配版面度量與鍵盤狀態發射 `MDL1` 繪圖清單）；schema 2 `theme.json` 僅作為 `@meow 6.x` 舊版相容路徑保留，舊版 `@meow ≤6.0`／`theme.json` 經相容轉接器進入同一條 `MDL1` 建構管線。所有內建官方皮膚（含五款基礎外觀 `current`、`classic`、`pixel`、`centenary`、`glyph` 與字景等官方皮膚）皆為第一方 `@meow 8.0` 腳本，走完全相同的前端檢查、能力預算與 `MDL1` 管線產生，零任何僅限原生的隱藏能力。

### 5.3 能力與 API

- 宣告插槽與頂層 `let`：`L§11.1`–`11.4` 的純函式、`kit.*`、`device.*`（沒有 `time`、`rand`、資料來源；插槽用到 `draw` 是 `E-SLT-002`）。
- 可選 `view backdrop`／`view overlay`：可使用 §3.1 的 `draw.*`（含 `draw.cat`、`draw.silhouette`、`draw.linearGrad`、`draw.radialGrad`、`draw.backdrop`、`draw.bezier`、`draw.ambient`、`draw.blend`），在底板之後或鍵帽之上繪製裝飾圖層。
- 第一方與 UGC 共用的宣告區塊能力（全部具明確預算並降階為 `MDL1`）：
  - `surface`：`material: glass | frosted | matte | enamel | pixel | glyph | metal | acrylic | leather | paper | holographic [PCT]`；`glass: (capsule | wave | cloud | flat) (soft | balanced | vivid)`；`glyphScene: auto | hills | sea | street | bamboo | snow | moon | fuji | hong-kong | volcano | desert | maple | lunar`（與 `draw.field` 的地名相同；舊拼法 `mountain`、`hongkong` 仍接受）、`depth: on | off`、`seam: top <0..40pt> bottom <0..40pt>`（字景世界模型能力；`seam` 見 §5.10 第 13 點）；`cats: (perched | edges | hidden) (auto | sculpted | classic | pixel | centenary | sakura)`，可再加 `scale <0.65..1.40>`（或百分比）與 `offset <-25%..25%>`（玻璃寬的比例，`offsetX` 同義），超出即夾回範圍。MDL1 的趴坐貓依此畫出：`roomScale` = 玻璃上方空間 ÷ 貓圖不透明高度，`fit = min(1, roomScale)`，`fit` 小於最小尺寸就不畫（先判斷，再套 scale，所以 scale 不會讓本來放得下的貓消失）；`scale = min(fit × tweak.scale, roomScale)`；`reach` 為貓在玻璃上可滑動的距離，左貓位移 `offset × 玻璃寬` 夾在 `[min(0, reach), max(0, reach)]`，右貓夾在 `[min(0, −reach), max(0, −reach)]`；左貓可見範圍左右各外擴 4 單位後與右貓可見範圍重疊（即兩貓相距不足 4 單位）則不畫趴坐貓。與 Android `CatSeats.seat` 同一公式；iOS `CatStage` 須照此套用。趴坐貓壓不壓鍵、壓不壓候選格、出不出畫面，看的是**露出的部分**：貓圖的不透明範圍，躲在玻璃後的貓只算到腳下的玻璃邊（錨點列，與 Android `CatPlacement.touch` 的下緣相同），搭在玻璃邊上的爪子不算；不看畫布（貓縮到玻璃上方空間時，畫布透明的上緣本來就超出畫面頂，被玻璃遮住的下半截壓在候選格上是設計）。趴坐不成立（不是長條的列，或露出的部分壓到鍵或格）時貓改坐自由位；版面自帶的座位（`cat X: place | anchor`）也一樣，scale 與 offset 照樣作用：自由位以 scale 後的大小找位，版面座位以其中心縮放；之後水平移 `offset × 玻璃寬`，夾在畫面內，移到之處不合法（壓鍵、壓格、與另一貓相距不足 4 單位）就以 4 pt 一步往原位退回，取第一個合法處，都不合法則留在原位。沒設 scale／offset 的主題，座位與以前逐位元相同。版面座位只有 `mkd_build_thm` 會畫（它從主題的 `LAYO` 解出座位）；經 `MKDLayoutState` 或 JNI 平面緩衝的建置（`mkd_build_from_meow*`、`mkdBuildThmFromLayoutState`）沒有座位欄位，貓一律照上面的坐法。兩個 App 的鍵盤今天畫使用者主題都走後者，所以鍵盤上 `cat X: place | anchor` 不作用、`mkd_built_cats` 不會回 seat 3，Core 也不為這些規則發診斷（LAYOUT.md §14.6）。貼邊（`edges`）不套 scale／offset：解析時即丟棄，兩個 app 的工坊也隱藏這兩條滑桿；貼邊貓繞著玻璃端探頭、半身在玻璃下，位移會讓他離開玻璃端，縮放會與玻璃厚度脫節。貼邊配 `auto` 樣式的標準畫法是 Core 的立體黏土探頭（`CAT_STYLE_SCULPTED` + `CAT_POSE_PEEK`，iOS 相同；Android 照此畫），`classic` 是經典坐姿加尾巴，`pixel` 是像素探頭圖，`centenary` 是百爪坐姿。貼邊貓合不合法也看**露出的部分**：貓圖的不透明範圍（以 `cat_aspect` 寬的畫布計，不是 `BarFrame` 的座位框），候選格只與玻璃候選帶頂線以上的部分比；米米莫的下半身在玻璃下，莫莫的下半身蓋在列尾、候選列一路延伸到他下巴下的展開鍵（iOS、Android `CandidateRegionLayout` 皆如此），這些格子在他下面是設計；鍵與畫面邊界仍以整個不透明範圍判斷。米米莫在玻璃矩形頂（取整數 pt）分成兩段：以下在區 1、玻璃之前畫，以上在區 3 與其他貓一起畫，所以 `belowPopup` 的覆蓋層在他頭的下面。版面座位與自由位的整隻貓穿主題的畫風：`auto`／`sculpted`／`sakura` 是立體黏土探頭（`PEEK`），`classic`／`pixel`／`centenary` 是坐姿，座位就是 `cat_aspect` 寬的畫布。**Host 的寵物點擊範圍與無障礙框只有一個來源**：Core 畫在列表裡的貓。每次 `mkd_build_*` 之後（同一執行緒、輸入有變時才讀，不逐幀）呼叫 `mkd_built_cats(MKDBuiltCat out[2])`（JNI `NativeEngine.mkdBuiltCats(): FloatArray`，20 個浮點：米米莫、莫莫各 `[seat, rot, frameX, frameY, frameW, frameH, shownX, shownY, shownW, shownH]`）：`seat` 0 未畫、1 趴坐、2 貼邊、3 版面座位、4 自由位；`frame` 是 `CAT` op 畫的畫布（中心與高度取自 op，寬為 `cat_aspect`），`shown` 是露出的部分（直立外框；貼邊的米米莫截到玻璃遮住他之處（沒畫玻璃板就不截），莫莫截到玻璃候選帶頂線，他下半身下的展開鍵與候選格歸列自己點）；單位是鍵盤 pt，原點在鍵盤視圖左上（與 `MKDLayoutState`、`MLY1` 同一座標）。Host 以 `shown` 為底再加自己的最小點擊尺寸，不得在 Core 畫的列上自行重算座位。
  - `keycap`：`style: shape (rounded | pill | squircle | bevel | flat | circle | chamfer | stepped | open) [rim (none | hairline | foil | chrome | double | glow | stitched)] [profile (flat | concave | convex | pillow | enamel)] r <pt> opacity <pct> shadow <pct> border <pt> press (tint | scale | glow | stepped | open)`；`sculpt: depth <0..6pt> [skirt #L / #D] [bevel #L / #D] [light <deg>] [legend ...] [ornament ...] [subsurface <pct>]`；`hallmark: "<1..4字>" foil #L / #D`（過安全閘門）；開放鍵（`shape open`）專用：`legend: bits <1..6pt>`、`space: cap | rule`、`return: cap | plate`（見 §5.10 第 13 點）。
  - `effects`：`kinematics: sink <0..6pt> stiffness <80..600> damping <0.25..1.2> ripple <0..100%> tilt <0..8deg>`（發射 `0x50 ANIM_KEY`）；`particles: (none | petal | sparkle | snow | heart | star) density <0..2x> [#C1 ...]`（上限 24 顆活躍粒子）；`pressEffect`、`keyLight`、`returnTrigger`、`spaceTrigger`（發射 `0x52 ANIM_TELEMETRY`）。
- 頂層 `let` 可以依賴 `params`（使用者動滑桿時重新求值），不能依賴 `kit.*`／`device.*`（`L§6.1`）。
- 插槽的單位與數字怎麼印成舊文字、怎麼避開舊解析器的百分比猜測，規定在 `L§3.1`：`at ${…}%` 這類位置必須寫 `%` 或 `x`。
- `device.scheme` 在烘焙期不是固定值：烘焙器對亮、暗各評估一次；`scheme(a, b)` 建的顏色對直接對應亮／暗外觀。

### 5.4 資料來源

無。主題是 `params` 的純函式。

### 5.5 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| 編譯 + 烘焙燃料 | 共 6 000 000；選用 `view backdrop`／`view overlay` 各 2 000 000（`draw_ops` ≤ 2048、`area_units` ≤ 2048、`glyphs` ≤ 64，見附錄 theme view 預算）；對比取樣另外 4 000 000（上限 256 次烘焙） | 沿用（`L§14.3`、`L§8.4`） |
| `params` | ≤ 12 | 沿用 |
| 產生器展開 | 總行數 ≤ 64；`motifs` ≤ 8、`layers` ≤ 16、rig 節點 ≤ 12，邊展開邊檢查 | 沿用 |
| `MDL1` 清單與材質上限 | 單份清單 ≤ 1 MiB、一般主題 `op_count` ≤ 4 096（`material: glyph` 含字景世界上限 65 535、`GLYPH_RUN` 總字形 ≤ 32 768）；`MATERIAL_BACKDROP` ≤ 64；`SHADER_DEF` ≤ 2、`SHADE_RECT` ≤ 64；按鍵粒子活躍數 ≤ 24 | KDL L3a 預算 |
| 輸出 `theme.json`（僅 `@meow 6.x` 相容路徑） | 既有 schema 的所有範圍、列舉、對比規則（`@meow 8.0` 直降 `MDL1`，不經過 `theme.json`） | 平台：`ugc_schema.rs` |
| 圖片資產 | 桌布 ≤ 800 px、鍵帽皮 ≤ 384 px、動態背景 ≤ 480 px × 12 格（擴充套件載入時的上限） | 平台 |
| 一個主題解碼後的 RGBA | ≤ 6 MiB | 平台：`MAX_THEME_DECODED_RGBA` |
| 分享 | 有 8.0 構造：`MPT3-` ≤ 44 KiB；沒有：`MPT2-` ≤ 24 KiB | 沿用 |
| `view` 的時鐘 | 讀時鐘的 view（`draw.field` 等）拿到的是**宿主時鐘對 12 000 ms 取餘**（`VIEW_CLOCK_PERIOD_MS`），以 30 Hz 重建：任何長度不整除 12 秒的循環在換圈處會跳一次；閃爍閘門（`FEEL-ENV.md` §4）因此能把整個週期的 360 個 tick 看完。這是 Core 側的合約（`views_at`），原生宿主不用改，但**自己呼叫 `views_at` 的路徑**要走同一個函式 | `flash.rs` 設計 §2 |
| 擴充套件內的執行期成本 | 現況：Core 前端與 `script-vm` 都連結進擴充套件，主題 `view` 依 `mkd_built_clock_hz`（一般 30 Hz、字景 12／20 Hz）重建清單（`builder.rs`）。目標（C1）：證明 view 與時間無關就只烘一次（`clock_hz = 0`、靜態待機 0 Hz）；`draw.field` 字景保留時脈。目標（C2）：擴充套件只讀 `THM1`，用 Core 固定程式組清單，不求值 Mew | `DESIGN` §0；計畫 v2.1 §0 |

#### 5.5a P1 目標上限（C0 重訂；C2／C8 實作前仍以上表為準）

編譯移到主 app 之後，上限依工坊產出的最壞情況重訂。超出一律在**編譯時**報 `E-BUD`，指出哪一層、哪一項；執行期不再有靜默丟棄。

| 項目 | 現行（`limits.rs`） | P1 目標 |
| --- | --- | --- |
| 原始碼 | 程式 32 KiB／資料 64 KiB | 128 KiB |
| token | 6 000 | 24 000 |
| 函式 | 64 | 128 |
| 字串字面量 | 16 個、每個 24 字 | 64 個、每個 48 字（上架前複查） |
| sprite | 16 | 64 |
| `params` | 12 | 32（新增 enum、bool、color 型別與分組） |
| 著色器函式 | 每個目標 2 個 `SHADER_DEF` | 一個 `SHDR` library 最多 8 個 |
| 每個 view | `draw_ops` ≤ 256、燃料 120 000 | ≤ 1 024 op、≤ 64 KiB、燃料 400 000；靜態 view 只烘一次 |
| 每份 `MDL1` 清單（非字景） | ≤ 1 MiB、`op_count` ≤ 4 096 | ≤ 4 096 op、≤ 256 KiB（字景 `material: glyph` 維持 65 535 op） |
| 圖片槽位 | 4 | 20（MDL1 v3） |
| 圖片解碼上限 | 4 MiB（`host/table.rs` `image_bytes`） | 6 MiB，與舊 `theme.json` 相同；`motionBg` 是串流素材，單幀長邊 ≤ 480、同時常駐 2 幀（約 1.8 MiB 以內） |
| `THM1`（不含素材） | — | ≤ 1 MiB；`LAYO` ≤ 256 KiB |
| 版型函式燃料 | — | 每次 ≤ 200 000、合計 ≤ 20 000 000 |

格式規範在 [MDL1.md](MDL1.md) §3.5–§3.9、[THM.md](THM.md)、[LAYOUT.md](LAYOUT.md)。

### 5.6 生命週期

匯入 → `meowpuut-script` 前端（檢查 → 常數摺疊 → 宣告區塊展開與 T1 `view` 求值）→ 對比規則 → 安全閘門 → 直接降階至 `meowpuut_script::drawlist`（`MDL1`）→ 原子安裝（`@meow ≤6.x` 舊腳本與既有 `theme.json` 僅走相容路徑／轉接器進入同一 `MDL1` 管線）。之後每次使用者動滑桿，重跑摺疊／展開與 `MDL1` 發射（含局部髒區更新），不經過 `theme.json`。所有內建官方皮膚與匯入主題共用這條管線與能力預算，無隱藏的原生特權。原始碼存在主 app 私有的 `sources/<id>.meow`（`L§14.2`）。

### 5.7 失敗行為

| 情況 | 使用者看到 |
| --- | --- |
| 匯入時檢查失敗 | Studio 顯示診斷和「複製修復提示」；主題沒有安裝 |
| 動滑桿讓目前的值不過對比規則 | 滑桿仍可拖（拖動中只烘目前的值），預覽上有標記；安裝鈕停用，直到回到合格範圍 |
| 匯入／發布（或放手驗證）時的取樣（一次只變一個參數，`L§8.4`）有不過的，或達 256 次／4 000 000 燃料上限而未檢完 | `W-CON-001`，分別指出預設值失敗、各軸首個失敗值或未完整覆蓋；不擋安裝 |
| 展開超過區塊數量上限 | `E-GEN-002`，指出是哪個產生器 |
| 擴充套件載入已安裝主題失敗（完整性不符） | 和今天一樣：退回預設皮膚 |

執行期沒有腳本在跑，所以沒有執行期的失敗。

### 5.8 平台對照

| 項目 | iOS | Android |
| --- | --- | --- |
| 降階與烘焙在哪 | 主 app（Rust `meowpuut-script`，feature `script`）直降 `MDL1` | 主 app（同一個 JNI 函式庫）直降 `MDL1` |
| 擴充套件／IME（現況） | 通用 `MDL1` Metal GPU 重播器；同時連結 Core 前端與 `script-vm`，主題 `view` 在擴充套件內重建（畫布模式另在擴充套件內跑 `MBC1` VM） | 通用 `MDL1` GPU 重播器（API 33+ AGSL、API 26–32 GLES 3）；同一個 JNI 函式庫在 IME 內重建清單 |
| 擴充套件／IME（目標，C2 起） | 讀 `THM1`，`mkd_layout_resolve` → `mkd_build_thm` → Metal 重播；不求值 Mew | 同左（AGSL／GLES3） |
| IME 載入 UGC 的條件 | 既有規則 | 只有 Studio 授權解鎖時 |
| 輸出一致嗎 | 同一份 `MDL1` 繪圖清單與 `MKDFrameState` 動畫數學（`theme.json` 僅為 `@meow 6.x` 相容路徑） | 同一份 |

### 5.9 範例：可調的山景主題（T1）

```meow
@meow 8.0 for keyboard.theme

params {
  warmth: num = 0.08 in 0..0.16
  ridges: num = 3 in 2..5 step 1
}

let paper = hsl(warmth, 0.30, 0.93)
let ink = hsl(warmth + 0.55, 0.28, 0.16)
let tint = scheme(hsl(warmth + 0.5, 0.36, 0.34), hsl(warmth + 0.5, 0.34, 0.62))

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
  deck: ${paper} -> ${shade(paper, -0.06)} @ 180deg
  bar: ${shade(paper, 0.03)} ink ${ink} / ${mix(ink, paper, 0.35)}
  pill: #3E6B68 -> #2E5250 text ${paper}
  keys: ${shade(paper, 0.04)} util ${shade(paper, -0.08)} text ${ink} border ${mix(ink, paper, 0.7)} accent #3E6B68
}

motifs {
  for i in 0..ridges {
    mountainRange at ${(i + 0.5) / ridges * 100}% 84% scale ${0.85 + 0.2 * (i % 2)}x rot 0deg ${tint} @ 22%
  }
  if ridges <= 3 {
    moonPhase at 82% 22% scale 0.7x rot -10deg #C9A96E / #DFC189 @ 30%
  }
}

layout { }
type { }
```

`ridges = 5` 時 motif 是 5 個，`ridges = 3` 時是 4 個，都 ≤ 8。沒有著色器、沒有 view，推斷層級 T1。宣告區塊的行文法照 `LANGUAGE.md` 範例 A／B 的寫法。只有 `palette light`、沒有 `palette dark`／`keycap`／`effects` 是合法的：舊解析器只要求至少一個調色盤區塊，其餘有預設值（已用現行的 `parse_meow_script_to_json` + `validate_and_rewrite` 對展開後的等價文字確認過）。

### 5.10 鍵盤繪圖清單管線（`MDL1` KDL 宿主降階規範）

為了讓 iOS 與 Android 鍵盤從單一真相繪製（消除雙端各自實作材質、幾何、按壓與動畫造成的體驗漂移），Core 提供鍵盤繪圖清單建構器（C ABI 前綴 `mkd_`，定義於 `meowpuut.h` 的 `MEOWPUUT_KDL` 區塊）：

```text
第一方內建皮膚 (@meow 8.0) ─┐
匯入 @meow 8.0 主題原始碼 ──┴─► meowpuut-script 前端 (檢查 + 展開 + T1 view) ─┐
@meow ≤6.0 / theme.json 相容轉接器 ───────────────────────────────────────────┴─► meowpuut_script::drawlist (MDL1)
                                                                                         │
                                     雙端 GPU 重播器（Metal / AGSL+GLES3）+ MKDFrameState ◄┘（零每幀重建）
```

1. **內建外觀即第一方 `@meow 8.0` 檔案**：五款內建外觀（`current`、`classic`、`pixel`、`centenary`、`glyph`）皆以 `@meow 8.0 for keyboard.theme` 撰寫，與使用者／AI 匯入的 `@meow 8.0` 主題走完全相同的前端檢查、展開、T1 `view` 求值與 `MDL1` 發射管線（`@meow ≤6.0` `theme.json` 僅由相容轉接器轉入同一模型），沒有僅限原生的隱藏特效：立體鍵帽裙邊／剖面／斜角／邊框（`sculpt`／`profile`／`rim`）、字景世界（`material: glyph` + `glyphScene`）、耦合彈簧（`kinematics`）、按鍵粒子（`particles`）皆為具明確預算的 Mew 能力。原始檔為 `Meowpuut-Core/skins/builtin/<id>.meow`（建置時嵌入，與匯入同一份原始碼得到相同 `MDL1` 位元組）。`current`、`classic`、`pixel` 宣告 `params { palette: "rose" | "ocean" | "sage" | "lavender" | "amber" | "graphite" = "rose" }`：宿主依候選配色設定（`MKDLayoutState.palette_index` 0–5，同序；超出範圍為參數錯誤）填入，與使用者腳本的參數覆寫走同一路徑。
2. **輪廓代號 `ShapeKind`（`0x40..0x44`、`0x48` 共用）**：
   - `0` `rect`：直角矩形 `(x, y, w, h)`。
   - `1` `rrect`：圓弧圓角矩形，`r = clamp(param, 0, min(w, h) * 0.5)`。
   - `2` `squircle`：連續超橢圓圓角矩形（$p = 4$ 超橢圓角，對齊 iOS `.continuous`）。
   - `3` `stepped`：像素階梯角（`PixelOutline`），`d = min(param, min(w, h) / 5)`，四角各兩階正方形內縮，共 20 個頂點。
   - `4` `chamfer`：八角斜切，`c = min(min(w, h) * 0.28, max(4.0, param * 0.85))`。
   - `5` `wave`：波浪候選玻璃，`waves = max(2, round(w / 170))`、`amp = 0.065 * h`，兩端圓弧由 `smoothstep(0, 0.12, u) * smoothstep(0, 0.12, 1 - u)` 平滑收斂。
   - `6` `cloud`：雲朵候選玻璃，底座 `0.16 * h`，上方三圓丘 `(0.15, 0.58, 0)`、`(0.47, 0.75, 0.05)`、`(0.77, 0.56, 0.07)` 以二次多項式 `smoothMin`（`k = 0.10 * h`）融合。
3. **解析式陰影 `SHADOW_DROP (0x43)`**：以距離場 `d = sdf(shape, p - (x + dx, y + dy))` 單趟計算，`blur_radius <= 0.05` 時覆蓋率為 `clamp(0.5 - d * scale, 0, 1)`；否則 $\sigma = \max(0.25, 0.5 \cdot \text{blur})$，覆蓋率為 $0.5 \cdot \operatorname{erfc}(d / (\sigma \sqrt{2}))$。`shadow_flags` bit 0 為 1 時裁除本體內部（供半透明鍵帽使用）。
4. **字形圖集契約（`TEXT 0x0A`、`GLYPH_RUN 0x45`）**：
   - `atlas_id = 1`：Core 內建 12 px 像素字集（`MPGT` 俐方體 11 + Fusion Pixel 12，經 `mkd_pixel_atlas_r8` 匯出單張 `256×256` R8 貼圖），最近鄰取樣，三個重播器逐像素完全一致。
   - `atlas_id = 0`：一般鍵帽與候選字。真機執行期由平台於版面或候選變更時在原生倍率（2×／3×）光柵化至共用 R8 圖集並單次實例化繪製；一致性黃金測試則載入 Core 內建參考抗鋸齒 R8 圖集（`mkd_ref_atlas_r8`），寬度統一依 `mkd_text_width` 度量表計算。
5. **不重建清單的逐幀動畫評估（`MKDFrameState` 共用數學）**：
   版面或候選未變時**絕不每幀重建 `MDL1`**；鍵盤可見期間動態背景與著色器時鐘 `clock_ms` 持續依顯示更新率前進，**絕不因閒置、打字或省電而凍結停格**。
   - **按鍵包絡與釋放緩出（`ANIM_KEY 0x50`）**：對觸控槽 `(down_ms, up_ms)`，按下瞬間（`clock_ms >= down_ms` 且未放開）`press_t = 1.0`；放開後（`dt_up = clock_ms - up_ms >= 0`）令 $u = \operatorname{clamp}(\text{dt\_up} / \text{release\_ms}, 0, 1)$，三次緩出 $\text{easeOut}(u) = 1 - (1 - u)^3$，則 `press_t = 1.0 - easeOut(u)`（預設 `release_ms = 90`）。
   - **二維耦合鄰鍵彈簧（`stiffness > 0`）**：對最近 8 次點擊（$0 \le \text{age\_s} < 0.85$），令 $\omega = \sqrt{\operatorname{clamp}(K, 80, 600)}$、$\zeta = \operatorname{clamp}(D, 0.25, 1.2)$、$\omega_d = \omega \sqrt{\max(0.05, 1 - \min(0.95, \zeta^2))}$，正規化距離 $d = \operatorname{hypot}(\Delta x, 0.72 \Delta y)$：
     - 本鍵（$d < 0.055$）：$\Delta y_{\text{spring}} += \text{sink} \cdot e^{-0.55 \zeta \omega \cdot \text{age\_s}} \cos(0.65 \omega_d \cdot \text{age\_s}) \cdot 0.75$；
     - 鄰鍵漣漪（$0.055 \le d < 0.36$、$t' = \text{age\_s} - 0.13 d > 0$）：$\Delta y_{\text{spring}} += \text{sink} \cdot 0.56 \cdot \text{ripple} \cdot e^{-5.8 d} \cdot e^{-0.52 \zeta \omega t'} \sin(0.55 \omega_d t')$；
     - 總下沉夾限於 $[-0.45 \cdot \text{sink}, 1.25 \cdot \text{sink}]$，縮放 $s = \operatorname{clamp}(1 - \Delta y / 85, 0.92, 1.03) \cdot \operatorname{mix}(1, s_{\text{press}}, \text{press\_t})$。
   - **按鍵特效與全盤觸發（`press_effect`、`ANIM_TELEMETRY 0x52`）**：以 $p = \operatorname{clamp}(\text{age\_ms} / \text{duration\_ms}, 0, 1)$、$\text{fade} = 1 - p$ 繪製 `ripple`、`neonBurst`、`spotlight`、`keyBounce`、`confetti` 以及 `waveCross`、`radialWave`、`carriageSweep`（450 ms）、`wideRipple`（420 ms）。點擊超過 **1000 ms** 後，`hitUV` 強制歸零為 `(-10, -10)`、`hitAge = 1e6`（`L§8.6` 第 5 點）。
6. **髒區追蹤（`LAYER_REGION 0x53` 與 `mkd_compute_damage`）**：清單切為四個邏輯區（0 底板、1 候選列、2 鍵格、3 特效覆蓋層），各自攜帶包圍盒與 `content_hash`。靜態外觀待機時髒區數為 0（0 Hz 重繪）；單鍵按壓或釋放時只回傳受影響鍵帽（含陰影與漣漪外擴）的最小聯集矩形；候選字更新時只重繪區域 1。
7. **Core 留在行程裡的東西與釋放入口**：建構器跨次保留兩種東西，都有上限，宿主照下表呼叫就會歸零，不必自己記狀態。
   | 保留的東西 | 上限 | 釋放入口 | 宿主何時呼叫 |
   |---|---|---|---|
   | 烘焙好的 Mew 主題（內建皮膚與 `@meow` 主題） | 4 筆（最近用過的留下，每筆含 view 最多約 2 MiB） | `mkd_release_bakes`（JNI `NativeEngine.mkdReleaseBakes`） | 收起後走宿主既有的隱藏層級條件（iOS `KeyboardMemory` 的 `.hidden`，與其他行程層級快取同條件；Android `onTrimMemory` 的 `shouldReleaseHidden` 分支）、記憶體壓力、IME `onDestroy`；不要每次收起都放（下次叫出要重烘）。下次 build 自動重烘，畫面相同 |
   | 字景世界 | 4 個 | `mkd_glyph_hide` 只留這次顯示期間（上次 hide 之後）build 過的世界；`mkd_glyph_release` 全部放掉 | 每次鍵盤離開都呼叫 `mkd_glyph_hide`，**不管穿的是哪個皮膚**，重複呼叫無害；記憶體壓力與 IME `onDestroy` 呼叫 `mkd_glyph_release` |

---

## 6. `keyboard.theme`：反應效果（著色器）

這不是另一個宿主 id。它是 `keyboard.theme` 的第二種執行方式：主題裡**會動、會對打字有反應**的部分，在 8.0 只有著色器一條路。

### 6.1 設定檔

和 §5.1 相同。差別只在執行方式。

### 6.2 執行方式

可上 GPU 的頂層 `fn` 由 `deckShader`／`capShader` 區塊用 `use` 綁定，經 `meowpuut-script::shade`（`L§10`）直接發射目標著色器並降階進 `MDL1`：

| 路徑／目標 | 發射與降階目標 | 客戶端 |
| --- | --- | --- |
| `@meow 8.0` 主路徑（L2＋L3a） | `MSL`（iOS）／`AGSL` 與 `GLES 3`（Android）：經 `meowpuut-script::shade` 發射後寫入 `MDL1`（`0x49 SHADER_DEF` + `0x0E SHADE`／`0x48 SHADE_RECT`） | 雙端通用 `MDL1` GPU 重播器直接編譯並執行 |
| `@meow 6.x` 相容路徑 | `LEGACY`：舊交集方言寫進 `theme.json`（`surface.deckShader`／`keycap.capShader`），再經相容轉接器進 `MDL1` | 僅保留給舊版相容 |

沒有 CPU 端的反應層：沒有 `state`、沒有 `on`、沒有 `time.*`。所有內建官方反應皮膚亦透過同一 `meowpuut-script::shade` → `MDL1` 管線產生。

### 6.3 輸入

照 `L§10.2`，按參數名綁定，任意子集、任意順序。

| 綁定點 | 一般輸入 | GPU 專用（被污染）輸入 |
| --- | --- | --- |
| `deckShader` | `uv`、`time`、`accent`、`dark` | `energy`、`hitUV`、`hitAge`、`wpm`、`combo`、`tapCount` |
| `capShader` | `keyUV`、`deckUV`、`time`、`isUtil`、`keyColor`、`accent`、`dark` | `energy`、`pressAge` |

**版面和按鍵（只有 `deckShader`，只給從原始碼直接畫的皮膚）。** 內建皮膚和簽過名的皮膚包可以多用下面這些；編譯成 THM 的皮膚（包含所有匯入的皮膚）用了就是 `E-SHD-006`，安全分級沒有放寬。長度單位都是 pt。

| 輸入 | 型別 | 說明 |
| --- | --- | --- |
| `deckSize` | `vec2` | 整塊底板的大小；`uv * deckSize` 就是 pt 座標 |
| `wordGap` | `num` | 這一點離最近的字框多遠，0（在字上）到 32。鍵上是字框的大小；候選列和面板整塊都算有字，所以看不出打了什麼、打了多少 |
| `keyEdge` | `num` | 這一點到最近那顆鍵的框多遠，框裡是負的，-16 到 16 |
| `keyKind` | `num` | 最近那顆鍵做什麼：0 其他、1 空白、2 return、3 shift、4 shift 開、5 大寫鎖定、6 刪除、7 home、8 分頁、9 開著的分頁、10 候選字、11 選中的候選字、12 面板（同 `thisKey.name`，§3.1a），13 一鍵有好幾個字母（九宮格） |
| `keySeed` | `num` | 最近那顆鍵的編號除以 16 的餘數，給每顆鍵一點不同；九宮格的字母鍵（`keyKind` 13）自己從 0 數起，左上到右下是 0 到 8 |
| `hits` | `[vec4; 8]`（污染） | 最近 8 次按鍵，新的在前：鍵中心 x、y，按下多久（秒，按住時最多算到 1），放開多久（秒，還按著是 -1）。空的是 `(-1e4, -1e4, 1e6, 1e6)` |
| `hitKeys` | `[vec4; 8]`（污染） | 同一次按鍵的鍵：半寬、半高、`keyKind`、手指的 x |
| `stir` | `vec2`（污染） | 打字的勁：x 是 0 到 1，每次按下和放開各加 0.22，0.42 秒退到約三分之一，小到看不見就是 0；y 是它對時間的累積，停手時停在原地 |

- `hits`、`hitKeys` 只能用 `for i in 0..8` 的 `i` 或常數取。放開 1000 ms 後那一筆就消失（`L§8.6` 第 5 點）；敏感欄位和「減少動態效果」時永遠是空的。
- 這些值全部由 Core 算（`mkd_scene_live`、`mkd_scene_field`，`MDL1.md` §3.9）。`wordGap`、`keyEdge`、`keyKind`、`keySeed` 是 GPU 從一張 1 px/pt 的小圖讀的，換頁才重畫那張圖；皮膚的 CPU 端沒有辦法讀它。
- 這樣的著色器不透明度可以到 1，自己畫滿整塊底板；一般的 `deckShader` 仍然最多 0.92。
- 只讀這些、不讀 `time` 等舊輸入的著色器，沒有按鍵在動、`stir` 也是 0 時，鍵盤不再重畫。

- 污染輸入只能經 `use` 進到 GPU；任何 CPU 呼叫路徑是 `E-TNT-001`（`L§10.3`）。
- `energy` 是打字時序衍生的訊號，屬於污染輸入（`L§10.3`）。
- `energy`、`dark`、`kit.*`、`scheme`、`noise`、`noise2` 在 `LEGACY` 目標不可用（`E-SHD-006`，`L§10.4`）。
- **點擊位置的逾時（`L§8.6` 第 5 點）：** 最後一次點擊 1000 ms 後，宿主餵給著色器的 `hitUV` 變成 `(-10, -10)`、`hitAge` 與 `pressAge` 變成 `1e6`。所以著色器沒辦法把「最後按了哪裡」一直留在畫面上。這條對舊的 6.0 著色器同樣生效，淡出時間超過一秒的舊漣漪會被截短。

### 6.4 資料來源

只有上表的 uniform。它們由宿主的原生程式碼算出（點擊位置與計數），腳本的 CPU 端永遠拿不到。

### 6.5 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| 每像素迭代 | ≤ 64 | 沿用 |
| 每像素靜態燃料上界 | ≤ 2 000（`E-SHD-007`）；讀了 §6.3 版面和按鍵輸入的 `deckShader` ≤ 6 000 | 沿用（`L§10.1`）。擋住不用迴圈的倍增呼叫。6 000 那一條匯入的皮膚用不到，因為它們讀不到那些輸入（`E-SHD-006`） |
| 閃爍 | 匯入時取樣（`L§16.4a`）：24 × 16、2 秒內 30 張，不過是 `E-SHD-010` | 沿用 |
| `MDL1` 著色器輸出 | `SHADER_DEF` `code_len` ≤ 8192 位元組（合法 UTF-8）；`SHADE_RECT` ≤ 64 實例；畫布 VM 每個 view ≤ 160（`limits::SHADE_RECTS`） | 沿用（`L§16.4`、`H§5.5`） |
| `LEGACY` 輸出（僅 `@meow 6.x` 相容路徑） | 24–4096 位元組、最多 2 個 `for`、沒有 7 位以上的連續數字、過現行 token 黑名單；發射規則在 `L§10.4` | 平台：`crates/meowpuut-skin/src/ugc_schema.rs` |
| iOS 底板著色器的畫布 | drawable ≤ 384×264 px、2 個 drawable，依顯示更新率運行；背板約 0.77 MiB | 平台：iOS 鍵盤的底板著色器畫布 |
| 可見期間動態運行 | **鍵盤可見期間持續依顯示更新率前進，絕不因閒置、打字或省電／低耗電模式停格**（僅減少動態效果、鍵盤隱藏或使用者選用省電畫質檔位時調整） | 平台規則與 §5.10 |
| iOS 鍵帽著色器 | 由 `SHADE_RECT (0x48)` 於 GPU 實例化／共用圖集即時著色（`@meow 6.x` 相容路徑可採靜態烘培圖集） | KDL L3a 與 §6.8 |
| Android 底板著色器 | API 33+ 即時 `RuntimeShader`（AGSL）；API 26–32 由 GLES 3 GPU 著色器即時執行（可見期間不因閒置停格） | §6.8 與 KDL L3a |
| CPU 後備（僅離線海報與預覽） | Rust 參考光柵（`time` = 0、污染輸入歸零）；解析度從 96 × 64、48 × 32、24 × 16 中選「像素數 × 每像素上界 ≤ 2 000 000」的最大者 | 沿用（`L§10.5`） |
| pipeline 快取 | 2 | 平台 |

### 6.6 生命週期

匯入時由 `meowpuut-script::shade` 檢查、閃爍取樣並發射 `MSL`／`AGSL`／`GLES 3` 寫入 `MDL1`（`SHADER_DEF` + `SHADE`／`SHADE_RECT`）→ 擴充套件通用 `MDL1` 重播器於背景佇列編譯原生著色器（iOS `makeLibrary(source:)`／Android `RuntimeShader` 或 GLES 3 Program）→ 鍵盤可見期間持續依顯示更新率即時渲染（絕不因閒置或低耗電暫停）→ 收到記憶體警告時丟掉快取管線並於需要時重編。`@meow 6.x` 舊腳本則維持 `LEGACY` → `theme.json` 相容路徑進入 `MDL1`。

### 6.7 失敗行為

| 情況 | 使用者看到 |
| --- | --- |
| 函式不可上 GPU、輸入名錯、迭代太多、每像素成本太高、閃爍 | 匯入時 `E-SHD-002`／`003`／`004`／`007`／`010`，主題沒有安裝 |
| 8.0 檔頭配上解析不了的 C 風格著色器內文（含 L1 尚未提供舊 C 前端的情況） | `E-SHD-008`。只有 6.0 以前的檔頭才會退回原文貼入（`L§2.3` C4）；舊 C 前端屬 L2 |
| `LEGACY` 輸出太長（僅 `@meow 6.x` 相容路徑） | `E-SHD-005`，提示縮短或改用 `@meow 8.0` `MDL1`（`MSL`／`AGSL`／`GLES 3`）目標 |
| 平台編譯器拒絕（理論上不該發生） | 底板沒有著色器層，其餘照常；平台訊息只進內部日誌（`L§10.4`） |
| Android API < 33 | GLES 3 GPU 著色器即時執行（僅離線海報與不支援裝置才退回 Rust 靜態圖） |
| Android 的敏感輸入框（密碼類、無痕模式、電話類；清單在 `C§4.5`） | **所有顯示點擊位置的效果停止**，包括舊的 `hitUV` 著色器（`L§8.6` 第 5 點） |

### 6.8 平台對照

| 項目 | iOS | Android |
| --- | --- | --- |
| 底板著色器 | Metal，即時（鍵盤可見期間持續依顯示更新率運行，不因閒置停格） | AGSL，API 33+ 即時；API 26–32 由 GLES 3 GPU 著色器執行 |
| 鍵帽著色器 | GPU 圖集／實例化繪製（`SHADE_RECT 0x48`） | API 33+ AGSL 圖集已編譯執行；API 26–32 GLES 3 圖集執行；離線海報用 Rust 光柵烘焙 |
| 鍵帽視覺一致 | `MDL1` 單一清單重播 | 與 iOS 共用同一份 `MDL1` 與動畫數學，一致 |
| 錯誤訊息 | Rust 前端，一致 | 同左 |
| 省電模式與動態效果 | 鍵盤可見期間不因低耗電模式或閒置停格；僅於隱藏、「減少動態效果」或使用者主動選用省電畫質檔位時調整 | 同左 |
| 安全輸入框 | 系統換成系統鍵盤 | IME 自己負責，見上 |

### 6.9 範例：點擊漣漪與鍵帽光澤（T1，著色器）

```meow
@meow 8.0 for keyboard.theme

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
  deck: #E9EEF4 -> #D7E0EA @ 180deg
  bar: #F1F4F8 ink #1E2A36 / #5B6B7A
  pill: #35618C -> #264A6E text #F6F9FC
  keys: #F3F6FA util #DCE4EC text #1B2733 border #AEBCCB accent #35618C
}

fn ripple(uv: vec2, time: num, hitUV: vec2, hitAge: num, accent: vec3) -> vec4 {
  let d = distance(uv, hitUV)
  let ring = 1.0 - smoothstep(0.0, 0.03, abs(d - hitAge * 0.6))
  let fade = clamp(1.0 - hitAge * 1.6, 0.0, 1.0)
  let drift = 0.5 + 0.5 * sin(uv.x * 6.0 + time * 0.4)
  return vec4(mix(accent, vec3(1.0), 0.3 * drift), 0.10 + 0.5 * ring * fade)
}

fn glaze(keyUV: vec2, time: num, pressAge: num, keyColor: vec3, accent: vec3) -> vec4 {
  let band = 0.5 + 0.5 * sin((keyUV.x + keyUV.y) * 5.0 + time * 0.6)
  let lift = clamp(1.0 - pressAge * 3.0, 0.0, 1.0)
  return vec4(mix(keyColor, accent, 0.25 * band + 0.5 * lift), 0.5)
}

deckShader @ 36% { use ripple }
capShader @ 40% { use glaze }

layout { }
type { }
```

- `ripple` 用了污染輸入 `hitUV`、`hitAge`；它只被 `use` 綁定，沒有任何 CPU 呼叫路徑，所以合法。
- 兩個函式都沒有迴圈，只用 `distance`、`smoothstep`、`clamp`、`sin`、`abs`、`mix`，在 `LEGACY` 相容與 `MSL`／`AGSL` 目標皆有原生對應；`mix(accent, vec3(1.0), 純量)` 是 `L§11.1` 的混合多載。
- 透過 `MDL1` `SHADE_RECT (0x48)` + `SHADER_DEF (0x49)`，`glaze` 於雙端 GPU 即時著色並呈現 `pressAge` 按鍵反饋（僅 `@meow 6.x` 相容路徑或離線海報會採靜態烘焙）。

---

## 7. `keyboard.canvas`：鍵盤畫布

### 7.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `keyboard.canvas`／`canvas` |
| 最高層級 | T2 |
| 執行方式 | `Live` |
| 能力 | `draw`、`kit`、`device`、`cats`、`time`、`rand`、`clock`、`date`、`pads`、`touch`、`save`、`sfx`、`haptic` |
| **沒有** | `text`、`battery`、`session`、任何打字訊號 |
| 規範 | **`CANVAS.md`**。本節只是摘要 |
| 事件 | `start`、`tick`、`pause`、`resume`、`press(p)`、`release(p)`、`touch(t)` |
| view | 不具名的 `view`，必要 |
| `cart` 鍵 | `needs`、`rate`、`poster`、`posterLoop`、`pads` |
| 座標空間 | `Fixed{320, 160}` |
| `typing_signals` | 否 |

### 7.2 執行方式與三個落點

VM 在工作執行緒上跑 `on` 處理器與 `view`，繪圖清單由宿主原生重播（`L§8.4(c)`）。同一個程式有三個落點，依里程碑開放：

| 落點 | 里程碑 |
| --- | --- |
| **主 app 內的鍵盤形狀播放器**（永遠是保底） | L4a |
| 鍵盤擴充套件，只有隨 app 附帶的程式 | L5 |
| 鍵盤擴充套件，使用者匯入的程式 | L6 |

### 7.3 版面、pad、輸入、聲音：見 `CANVAS.md`

第 1 版的本文在這裡定義了自己的版面（44 pt 橫條、舞台、舞台下方 ≥ 48 pt 的獨立 pad 區）和 `one`／`two`／`three`／`piano`／`grid` 五種 pad。那一套**已經取消**。現行的規範：

| 主題 | 位置 | 一句話 |
| --- | --- | --- |
| 畫面配置 | `C§3` | 上方宿主橫條、中間 320 × 160 的畫布（三排字母鍵的位置）、下方宿主底列；程式只擁有畫布 |
| pad 版面與樣式 | `C§6.2`、`C§6.3` | `none`／`one`／`two`／`keys`；樣式 `outline`／`hidden`；pad 疊在畫布上，不是獨立的區域 |
| 輸入 | `C§7` | `press`／`release`／`touch`；最多 4 根手指；`pad.*`、`touch.*` 查詢 |
| 聲音與觸覺 | `C§9` | `sfx.play`、`sfx.note`、`haptic.tap`；速率與靜音規則 |
| 進入、離開、敏感輸入框、檢舉 | `C§4` | 只能由使用者進入；一點離開 |
| 隱私論證 | `C§5` | 程式看不到打字，也沒有數位的輸出管道 |

7.0 草稿已廢棄，它的五種版面不遷移（`L§2.4`）；其中單鍵、雙鍵對應到 `one`／`two`，其餘三種沒有對應物。

### 7.4 資料來源

只有輸入事件、`time.*`、`rand.*`、`save.*`、`kit.*`、`device.*`，以及分鐘精度的 `clock.*`、`date.*`（被記錄的輸入，`L§15`）。

- `kit.*` 來自目前鍵盤主題**烘好的靜態調色盤**（`L§9.3`），絕不含打字衍生的東西。
- 亂數種子來自系統亂數，不得來自任何打字衍生的熵（`L§6.7`）。
- 進入畫布模式時，宿主的打字相關計數器（`wpm`、`combo`、`hitUV`…）不傳給 VM，`MPLEnv` 裡也沒有這些欄位（`L§16.5`）。

### 7.5 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| 頻率 | 宣告值，預設 30，最高 60 | `CANVAS-LIMITS.md` G-1：負載高時宿主只少取 `view`，不丟 tick |
| `start`／`tick`／每事件 燃料 | 100 000／40 000／8 000 | 沿用。40 000 ≈ 2 ms 的假設未驗證 |
| `view` 燃料（靜態、硬性） | 80 000 | `CANVAS-LIMITS.md` G-2 |
| 每格事件數 | ≤ 8，多的延到下一格 | 推論：8 × 8 000 = 64 000，和 `tick` + `view` 同量級，確保一格的總量有上界（≤ 144 000） |
| 狀態格／`save` | 1 024／256 格（`MSB1`） | 沿用 |
| 繪圖指令／面積／字形 | 1 024／1 024 單位／256（數字字形 ≤ 32）；`draw.glyphRow` 字格 ≤ 2 048 | `CANVAS-LIMITS.md` G-2 |
| `draw.shade` 目標函式／`sfx.note` 音色組合 | 2／2 | 沿用（`L§10.5`、`C§9.2`） |
| 繪圖清單緩衝 | 24 KiB | 沿用（`L§17.2`） |
| 畫布光柵 | ≤ 384×192 px | 推論：iOS 鍵盤著色器畫布 384×264 上限裡的 2:1 |
| 畫布點陣圖記憶體 | 384 × 192 × 4 × 2 張 ≈ 0.6 MiB | 推論：雙緩衝。相對於字景的 2.5 MB 很小 |
| VM | ≤ 256 KiB；鍵盤裡同時只有 1 個 | 沿用 |
| 進入前的記憶體餘裕 | `os_proc_available_memory()` ≥ 計畫用量 + 12 MiB | 平台：iOS 鍵盤字景的做法 |
| `sfx.play`／`sfx.note`／`haptic.tap` | 8／16／8 次／秒 | 沿用（`L§8.6` 第 6 點） |
| 閃爍 | 8 × 4 格裡，超過 3 次／秒的格子 < 8 格；Rust 端強制 | 沿用（`L§16.4a`） |
| 分享 | `MPT3-` ≤ 44 KiB；token ≤ 6000 | 沿用 |
| `save` 資料 | `MSB1` ≤ 2 160 位元組（≤ 32 欄位、256 格），只在本機，不匯出（`L§16.5a`） | 沿用（`mpl_vm_save`） |

鍵盤擴充套件的記憶體上限 Apple 沒有文件；約 48 MB 只是規劃數字，模擬器峰值已經到 50–67 MB。所以進入畫布前必須先釋放字景點陣圖、Metal pipeline、鍵帽圖集（`L§8.6` 第 8 點）。**L5 的出口條件是在最舊的支援機型上量出真正的上限。**

### 7.6 生命週期與失敗行為：見 `CANVAS.md`

規範在 `C§4`（進出）、`C§13.2`（超出預算時）、`C§14`（暫停與繼續）。第 1 版的本文有四處和它不同，都已經以 `CANVAS.md` 為準：

| 項目 | 現行規則 |
| --- | --- |
| 減少動態效果 | **不**造成暫停；程式應該讀 `device.reduceMotion` 自己減少晃動（`C§14.2`） |
| 用「返回打字」離開 | VM 以暫停狀態留在記憶體，同一次鍵盤呈現期間再進去會接著玩；鍵盤收起才釋放（`C§4.4`） |
| 記憶體餘裕不足 | 不進入畫布，選單上只顯示中性提示「目前記憶體不足，稍後再試」。**沒有按鈕、沒有連結，也不提 App**（作品只放在鍵盤） |
| 沒有完整取用 | 只列出隨 app 附帶的程式，沒有聲音。匯入的喵罐不出現在選單裡；主 app 的匯入畫面用文字說明「要在鍵盤上執行需要完整取用」 |

### 7.7 這個宿主特有的失敗

| 情況 | 使用者看到 |
| --- | --- |
| MAC 或結構驗證失敗 | 不執行；當成損毀，從選單移除，主 app 下次開啟時提示重新匯入 |
| 海報清單不合格（`L§16.4` 的驗證規則） | 選單上畫預設佔位（kit 底色 + 貓） |
| Android 的敏感輸入框 | 拒絕進入；已在畫布中則立即離開（`C§4.5`） |

### 7.8 平台對照

| 項目 | iOS | Android |
| --- | --- | --- |
| 主 app 播放器 | Studio 預覽，只列使用者匯入的喵罐 | 同左 |
| 鍵盤內 | L5／L6 | IME 可以回傳任意 View，技術上沒有阻礙 |
| 執行緒 | 序列佇列（字景模式），只有完成的影像回主執行緒 | `HandlerThread`（字景模式） |
| 重播 | Core Graphics | `android.graphics.Canvas` |
| 匯入的程式怎麼到鍵盤 | App Group，需要完整取用 | 同一個 app 行程，不需要額外權限 |
| 聲音 | 需要完整取用 | 不需要 |
| 觸覺 | 是否需要完整取用「未驗證」 | 不需要 |
| 安全輸入框 | 系統直接換成系統鍵盤 | IME 必須自己拒絕 |
| 鍵盤高度 | 只能畫在自己的主 view 內 | 畫布面板和打字鍵盤同高（第 1 版在這裡把「非全螢幕模式不超過半個螢幕」寫成平台規則，查不到出處，已刪） |
| `draw.shade` | 烘一次的貼圖（`L§10.5`） | API 33+ 即時；以下烘一次 |

### 7.9 範例：〈夜空撿魚乾〉單鍵遊戲（T2，完整）

原創玩法：米米莫撐著紙傘在夜空滑翔。按一下就往上噗一口氣；撿小魚乾得分；碰到飄浮的燈籠或飛出畫面就結束。Momo 在地面看著。這個範例和 `C§17.1` 的燈籠夜航是不同的玩法（那一個是穿過門的缺口；這一個沒有門，是閃避漂浮物並收集）。

```meow
@meow 8.0 for keyboard.canvas

cart {
  needs: cats draw kit pads rand save sfx time
  rate: 30
  poster: 45
  pads: one
}

struct Drifter { x: num, y: num, seed: num }

let W = 320
let H = 160
let CAT_X = 84
let CAT_R = 11
let GRAVITY = 420
let PUFF = -150
let SPEED = 96

sprite snack 7x5 [kit.accent, kit.deck] {
  .11..1.
  1111.11
  1211111
  1111.11
  .11..1.
}

save {
  best: num = 0
}

state {
  phase: "ready" | "flying" | "over" = "ready"
  y: num = 80
  vy: num = 0
  score: num = 0
  lanterns: list<Drifter, 5>
  snacks: list<Drifter, 3>
}

fn bobY(d: Drifter) -> num {
  return d.y + 9 * sin(time.t * 2.2 + d.seed * 6.28)
}

fn reset() {
  state.phase = "ready"
  state.y = 80
  state.vy = 0
  state.score = 0
  state.lanterns.clear()
  state.snacks.clear()
}

fn crash() {
  state.phase = "over"
  sfx.play("thud")
  if state.score > save.best {
    save.best = state.score
  }
}

on start {
  reset()
}

on press(p) {
  if state.phase == "over" {
    reset()
    return
  }
  state.phase = "flying"
  state.vy = PUFF
  sfx.play("pop")
}

on tick {
  if state.phase != "flying" {
    return
  }
  state.vy += GRAVITY * time.dt
  state.y += state.vy * time.dt

  if time.every(1.3) {
    state.lanterns.push({x: W + 20, y: rand.range(30, 130), seed: rand.next()})
  }
  if time.every(2.1) {
    state.snacks.push({x: W + 20, y: rand.range(36, 124), seed: rand.next()})
  }

  for l in state.lanterns {
    l.x -= SPEED * time.dt
    if hitCircle(CAT_X, state.y, CAT_R, l.x, bobY(l), 10) {
      crash()
    }
    if l.x < -24 {
      state.lanterns.remove(l)
    }
  }

  for s in state.snacks {
    s.x -= SPEED * time.dt
    if hitCircle(CAT_X, state.y, CAT_R + 4, s.x, bobY(s), 8) {
      state.score += 1
      sfx.play("chime")
      state.snacks.remove(s)
    }
    if s.x < -24 {
      state.snacks.remove(s)
    }
  }

  if state.y < 8 || state.y > H - 8 {
    crash()
  }
}

view {
  draw.clear(kit.deck)
  for i in 0..12 {
    draw.circle(hash(i) * W, hash(i + 40) * 96, 1, alpha(kit.ink, 0.35))
  }
  draw.rect(0, H - 6, W, 6, kit.deck2)
  draw.cat("momo", state.phase == "over" ? "sad" : "sit", 26, H - 20, 26)

  for l in state.lanterns {
    draw.line(l.x, bobY(l) - 20, l.x, bobY(l) - 10, kit.inkSoft, {width: 1})
    draw.rrect(l.x - 9, bobY(l) - 10, 18, 20, 7, kit.accent2)
    draw.circle(l.x, bobY(l), 3, alpha(kit.pillText, 0.8))
  }
  for s in state.snacks {
    draw.sprite(snack, s.x, bobY(s), {scale: 2})
  }

  draw.cat("mimimo", state.vy < 0 ? "puff" : "glide", CAT_X, state.y, 24)
  draw.number(state.score, W / 2, 22, {size: 18, color: kit.ink, align: "center"})

  if state.phase == "ready" {
    draw.text(L.tapToStart, W / 2, H / 2 + 34, {size: 13, color: kit.inkSoft, align: "center"})
  }
  if state.phase == "over" {
    draw.text(L.gameOver, W / 2, H / 2 - 8, {size: 16, color: kit.ink, align: "center", weight: "bold"})
    draw.text(L.best, W / 2 - 6, H / 2 + 14, {size: 12, color: kit.inkSoft, align: "right"})
    draw.number(save.best, W / 2 + 2, H / 2 + 14, {size: 12, color: kit.ink})
  }
  a11y(L.score, {value: state.score})
}
```

靜態檢查（L1 前端已通過；以下面積與手算細目為估計值）：

| 項目 | 值 | 預算 |
| --- | --- | --- |
| 層級 | T2（有 `state`、`on`、`list`、`rand`、`sfx`） | T2 |
| 狀態格 | 4 + (1 + 5×3) + (1 + 3×3) = 30 | 1 024 |
| `save` | 1 | 256 格 |
| 繪圖指令（靜態上界，`L§6.4`） | 清除 1 + 星星 12 + 地面 1 + Momo 1 + 燈籠 5 × 3 + 魚乾 3 + 米米莫 1 + 分數 1 + 待機提示 1 + 結算 3 + `a11y` 1 = 40（「待機」與「結算」是兩個獨立的 `if`，靜態上界把兩者相加） | 384 |
| 面積（最壞情況估計） | `clear` 64 + 地面 3 + 星星 12 + 燈籠 5 ×（繩子 1/16 + 燈身 1 + 燈芯 1）+ 魚乾 3 + 兩隻貓 2 + 文字與數字約 4 ≈ 99 | 384 |
| 字形（靜態上界） | 三個片語各 ≤ 12 + 兩個數字各 ≤ 3 + `a11y`（12 + 3）= ≤ 57；數字字形 ≤ 9 | 96；數字 32 |
| 效果 | `bobY` 是 `pure`（讀 `time.t`，不寫狀態）；`reset`、`crash` 是 `acts`，只被 `on` 呼叫 | — |
| 迴圈上界 | 全是常數或清單容量 | — |

- 同一個 `for s in state.snacks` 裡 `remove(s)` 可能被呼叫兩次（撿到且同一格出界）。重複 `remove` 同一個別名是冪等的（`L§5.2`）。
- 姿勢 `"sad"`、`"sit"`、`"puff"`、`"glide"` 與片語 `L.tapToStart`、`L.gameOver`、`L.best`、`L.score` 都在 §3.3、§3.4 的共用表裡；音色 `"pop"`、`"thud"`、`"chime"` 在 `Sound` 裡。
- `crash()` 在迴圈裡被呼叫後，迴圈仍會跑完這一格；這是預期行為（沒有從函式裡 `break` 外層迴圈的方法）。

---

## 8. `deco.widget`：小工具

### 8.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `deco.widget`／`widget` |
| 最高層級 | T1 |
| 執行方式 | `BakeViews`：每個時間軸項目一份繪圖清單 |
| 能力 | `draw`、`kit`、`device`、`cats`、`text`、`clock`、`date`、`battery` |
| 事件 | 無（寫 `on` 是 `E-TIR-001`） |
| view | `small`、`medium`、`large`，與 `cart.sizes` 一致 |
| `cart` 鍵 | `needs`、`sizes`、`refresh`、`entries` |
| 座標空間 | `Box`（pt／dp） |
| `typing_signals` | 否 |

### 8.2 執行方式

- **iOS**：主 app 依 §4 預烘時間軸，寫進 App Group；小工具擴充套件只重播。
- **Android**：小工具的 provider 跑在 **app 自己的行程**裡，所以更新當下直接呼叫 `mpl_vm_view` 求值（資料是新鮮的），用軟體光柵器畫成點陣圖，放進 `RemoteViews` 的 `ImageView`。Android 沒有時間軸，每次更新都要喚醒 app。

兩邊跑的是同一份 T1 位元組碼和同一個 `view`；差別只在「什麼時候求值」。

### 8.3 尺寸對應

| `sizes` | iOS 家族 | Android（預設格數） |
| --- | --- | --- |
| `small` | `systemSmall`（也用於 StandBy 與 CarPlay） | 2 × 2 |
| `medium` | `systemMedium` | 4 × 2 |
| `large` | `systemLarge` | 4 × 4 |

`box.w`／`box.h` 是該裝置上的實際尺寸。各機型的確切 pt 值不在先前的報告裡，「未驗證」；範例一律用 `box.*` 的比例定位，不寫死。

### 8.4 資料來源與新鮮度

`clock`、`date`、`battery`，新鮮度照 §4.4。顯示現在時間用 `draw.clock`，不要用 `clock.hour`／`clock.minute` 拼字串（§3.2）。

### 8.5 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| `view` 燃料 | 200 000／項目 | 沿用 |
| 每天的項目數 | ≤ 48 | 沿用。48 × 30 分鐘 = 一整天 |
| 涵蓋天數（F2／F3） | 7 | §4.4 |
| 繪圖指令／面積／字形 | 256／768 單位（12 倍畫面）／256 | 沿用 |
| 單一清單 | ≤ 16 KiB | 推論（§2.5） |
| 一次完整烘焙（最壞） | 一天 288 份清單 × 200 000 = 57 600 000 燃料；7 天去重後最多 672 份 | 推論。**這只是 VM 的燃料，不含光柵**。以每秒 2000 萬燃料估算，光是一天就約 3 秒（未驗證），所以烘焙是可續傳的佇列，每個切片 ≤ 20 000 000 燃料且 ≤ 10 秒（§4.5、`L§17.4`） |
| 光柵成本（點陣圖後備與 Android） | 每份清單「面積單位 ÷ 64 × 目標像素數」≤ 16 000 000 | 沿用（`L§17.4`）。large 小工具 3× 約 1092 × 1146 px = 125 萬像素，12 層疊繪是 1 500 萬。超過時光柵倍率從 3× 降到 2×、1× |
| 點陣圖後備的規模（iOS，重播器不可行時） | 每天 ≤ 8 個項目；**只烘使用者實際加到主畫面的尺寸與目前的外觀**；`views/` ≤ 8 MiB | 推論。288 張全尺寸 PNG（每張數百 KB）既烘不完也放不下；外觀切換後第一次開 app 或背景喚醒時補烘另一種 |
| `views/` 總量 | 繪圖清單 ≤ 2 MiB | 推論（§2.5） |
| `refresh` 下限 | 5 分鐘 | 平台 |
| iOS 擴充套件記憶體 | 重播器 + 一份清單；點陣圖後備時一張 ≤ 該尺寸 3× 的 PNG | 30 MB 上限未驗證 |
| iOS 轉場 | 項目切換時淡入淡出，≤ 2 秒，宿主固定 | 平台 |
| Android 點陣圖 | 一個小工具的所有尺寸桶合計 ≤ 3 × 螢幕寬 × 高位元組 | 平台上限是 6 ×（目標 API 37 起會丟例外）；取一半當餘裕。不透明的圖用 `RGB_565` |
| Android 更新 | `refresh` 夾到 ≥ `15min`（WorkManager）；`30min` 以上用 `updatePeriodMillis` | 平台 |
| Android provider 時限 | 一次更新（求值 + 光柵）必須在 10 秒的 broadcast 時限內 | 平台 |
| 分享 | `MPT3-` ≤ 44 KiB；token ≤ 6000 | 沿用 |

### 8.6 生命週期

| 階段 | iOS | Android |
| --- | --- | --- |
| 安裝 | 檢查 → 編譯 → 首次烘焙 → 寫 App Group → `reloadTimelines` | 檢查 → 編譯 → 首次更新 |
| 使用者加到主畫面 | 系統的小工具選單；設定畫面選哪個元件 | 系統的小工具選單 |
| 更新 | 擴充套件依 `index.json` 給時間軸；app 有機會時重烘 | WorkManager／`updatePeriodMillis` 喚醒 → 求值 → `updateAppWidget` |
| kit 或外觀改變 | 重烘全部 | 下次更新時生效，並立即推一次 |
| 移除 | 刪 `views/` | 同左 |

### 8.7 失敗行為

| 情況 | 使用者看到 |
| --- | --- |
| `view` 靜態上界超過預算 | 匯入時 `E-BUD-001`，元件沒有安裝 |
| 烘焙中 `R-DRAW`／`R-AREA` | 超出的指令不畫；Studio 的元件頁有警告。小工具上沒有任何錯誤文字 |
| `views/` 超過上限 | 烘焙器去重、提高 `refresh`、減少天數（§4.4）；仍超過就 `E-BUD-004` |
| 項目用完、app 沒機會重烘 | 停在最後一格；`draw.clock`／`draw.timer` 照常 |
| 清單檔損毀、不見，或沒通過重播器的驗證（`L§16.4`：長度、對齊、游標前進、堆疊成對） | **整份丟棄**，改畫元件的海報；連海報都不合格就顯示宿主的預設佔位（kit 底色 + 貓）。不做部分重播 |
| iOS 重播器遇到不認得的 opcode（較新的清單） | 驗證通過的前提下跳過該指令 |
| Android 點陣圖超過上限 | 降一級解析度重畫；仍超過就退回海報 |

### 8.8 平台對照

| 項目 | iOS | Android |
| --- | --- | --- |
| 求值時機 | 預烘（app 行程） | 更新當下（app 行程） |
| 電量新鮮度 | 上次烘焙時的值 | 每次更新時的值 |
| 呈現 | 繪圖清單重播（未驗證）或 PNG | 一律點陣圖 |
| 現在時間 | `draw.clock` → 系統日期文字 | `draw.clock` → `TextClock` 疊在點陣圖上；字型與對齊和 iOS 不會完全一樣 |
| 倒數 | `draw.timer` → 計時文字 | `Chronometer` |
| 進度 | `draw.progress` → `ProgressView`（未驗證） | `ProgressBar`，樣式受限，圓角與顏色可能對不上 |
| 系統著色 | tinted／clear 外觀下系統拿掉背景、把內容染成單色。重播器切到單色模式：第一個 `CLEAR` 或全幅矩形當背景被移除，其餘用 alpha 畫 | 沒有對應；Android 12+ 的動態色不套用（顏色來自 kit） |
| 鎖定／待機 | `small` 自動用於 StandBy，背景被移除 | — |
| 圓角 | 系統裁切 | 系統圓角 ≤ 28 dp |
| 互動 | 8.0 沒有；點擊開啟 app | 同左 |
| 動畫 | 只有項目切換的 ≤ 2 秒轉場 | 沒有 |

### 8.9 範例：晝夜貓窩（T1）

```meow
@meow 8.0 for deco.widget

cart {
  needs: battery cats clock date draw kit
  sizes: small medium
  refresh: 30min
}

kit {
  deck: #F6F1E7 / #1B1F24
  ink: #2B2A28 / #ECE7DC
  accent: #D98E5F / #F0A878
  radius: 22pt
}

fn napping() -> bool {
  return clock.hour >= 22 || clock.hour < 7
}

fn backdrop() {
  draw.rrect(0, 0, box.w, box.h, kit.radius, napping() ? shade(kit.deck, -0.10) : kit.deck)
}

fn batteryDots(x0: num, y0: num) {
  for i in 0..5 {
    let lit = battery.level > i * 0.2 + 0.05
    draw.circle(x0 + i * 11, y0, 3.5, lit ? kit.accent : alpha(kit.ink, 0.3))
  }
}

view small {
  backdrop()
  draw.clock(14, 34, {size: 26, color: kit.ink, weight: "bold"})
  draw.cat("mimimo", napping() ? "sleep" : "sit", box.w - 40, box.h - 38, 52)
  batteryDots(18, box.h - 18)
  a11y(L.battery, {value: round(battery.level * 100)})
}

view medium {
  backdrop()
  draw.clock(18, 40, {size: 32, color: kit.ink, weight: "bold"})
  draw.clock(18, 62, {size: 13, color: kit.inkSoft, format: "weekday"})
  for d in 0..7 {
    let today = d == date.weekday - 1
    draw.circle(24 + d * 16, box.h - 44, today ? 5 : 3, today ? kit.accent : alpha(kit.ink, 0.25))
  }
  batteryDots(22, box.h - 18)
  draw.cat("mimimo", napping() ? "sleep" : "loaf", box.w - 64, box.h - 50, 76)
  draw.cat("momo", napping() ? "sleep" : "peek", box.w - 128, box.h - 34, 44)
  a11y(L.battery, {value: round(battery.level * 100)})
}
```

- 新鮮度類別 F3（讀了 `battery` 和 `date`）：每天 48 個項目、預烘 7 天；`napping()` 一天只變兩次、星期幾一天變一次，去重後每個尺寸每種外觀一天只有 2 份不同的清單。電量點是烘焙當下的值，要等 app 被喚醒才更新。
- 沒有自由文字，所以 `needs` 裡不需要 `text`；無障礙描述用 `L.battery` 加 `value`，三種語言都對。
- 時間用 `draw.clock`，所以分鐘永遠是準的；`clock.hour` 只用來決定睡不睡，半小時的誤差無所謂。
- `napping`、`backdrop`、`batteryDots` 分別是 `pure`、`draws`、`draws`，只被 view 呼叫。

---

## 9. `deco.island`：動態島／Live Activity

### 9.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `deco.island`／`island` |
| 最高層級 | T1 |
| 執行方式 | `BakeViews`：狀態 × 步數 × 呈現位置的矩陣 |
| 能力 | `draw`、`kit`、`device`、`cats`、`text`、`clock`、`date`、`battery`、`session` |
| 事件 | 無 |
| view | `compactLeading`、`compactTrailing`、`minimal`、`expanded`、`lock`，全部必要 |
| `cart` 鍵 | `needs`、`session`、`states`、`steps` |
| 座標空間 | `Box`（pt） |
| `typing_signals` | 否 |

### 9.2 呈現位置與尺寸

尺寸出自 HIG，單位 pt。

| view | 用途 | `box`（393 寬機型） | `box`（430 寬機型） | 背景 |
| --- | --- | --- | --- | --- |
| `compactLeading` | 島的左側 | 52.33 × 36.67 | 62.33 × 36.67 | 固定黑 |
| `compactTrailing` | 島的右側 | 52.33 × 36.67 | 62.33 × 36.67 | 固定黑 |
| `minimal` | 多個活動並存時 | 36.67 × 36.67；**另外用 28 × 28 再烘一次** | 同左 | 固定黑 |
| `expanded` | 長按展開 | 371 × 高度 | 408 × 高度 | 固定黑 |
| `lock` | 鎖定畫面橫幅；沒有島的裝置；StandBy（放大 2 倍） | 371 × 高度 | 408 × 高度 | 可設定 |

- 「6 種呈現」= 上表 5 個 view + 窄版 minimal。iOS 27 的橫向與新機型會把 compact／minimal 限制在 28 pt 的圓內。`minimal` 的內容必須在兩種 `box` 下都成立，所以**請用 `box.*` 的比例定位，不要寫死座標**。
- `expanded` 與 `lock` 的高度由宿主固定為 **120 pt**（平台允許 84–160，超過 160 可能被截）。固定高度讓烘焙只需要一種尺寸。
- 島上的呈現（compact、minimal、expanded）背景永遠是黑色，改不了。在 `compactLeading`、`compactTrailing`、`minimal`（含窄版）、`expanded` 這四個 view 裡，`kit.dark` 固定為 `true`，所有 kit 顏色取暗色值；`draw.clear` 被忽略。
- `lock` 呈現分亮、暗各烘一次；view 裡的第一個 `draw.clear(c)` 變成 `activityBackgroundTint`。
- 島的外框色（`keylineTint`）取 `kit.accent`。
- **保留規則（`L§8.6` 第 11 點）：** `compactLeading`、`compactTrailing`、`minimal` 三個呈現裡，不得出現模仿系統相機／麥克風指示燈的小圓點。判定在烘焙後的清單上做：直徑 < 8 pt 的實心 `CIRCLE`／`ELLIPSE`／`RRECT`，顏色的飽和度 > 0.5，而且色相落在 20°–50°（橘）或 90°–150°（綠），就是 `E-SAF-005`。這是啟發式（未驗證誤判率）。
- 鎖定畫面與島上，`bolt` 圖示旁邊的數字如果不是從 `battery.level` 算出來的，Studio 給 `W-SAF-006`（假電量）。

### 9.3 `session`：工作階段的種類

Apple 的 HIG 要求 Live Activity 用在「有明確開始與結束」的事，Android 的 Live Updates 要求「使用者啟動、進行中、有時效」。所以每個島元件必須宣告它是哪一種工作階段：

| `session` | 是什麼 | 開始 | 結束 | Android Live Updates |
| --- | --- | --- | --- | --- |
| `focus` | 專注計時，可分輪 | 使用者在 app 或捷徑啟動 | 到時或使用者結束 | 可對應 |
| `countdown` | 倒數到某個時刻 | 同上 | 到時 | 可對應 |
| `charge` | 這次充電 | 使用者安裝的「接上電源」捷徑自動化（未驗證）或手動 | 拔掉或充滿，app 下次執行時結束 | 不對應（由別人觸發，不算使用者啟動） |
| `outing` | 桌寵「出門」陪伴一段時間 | 使用者啟動，必須選長度 | 到時 | **不對應**（屬於裝飾性資訊，政策不允許） |

- `outing` 要有使用者選的長度和明確的結束。
- 不得用來顯示廣告或促銷。逐字面量的安全閘門擋 URL 與品牌名；輸出閘門（`L§7` 第 13 步）再對**每一份烘好的清單**把所有文字依閱讀順序串接後檢查一次，擋住用相鄰的短字面量拼出來的詞、連續 7 位以上的數字，以及畫出來的 QR。除此之外靠檢舉。

### 9.4 步數怎麼前進

見 §4.6。重點重述：`session.step` 與 `session.state` 只有在 app 取得執行時間時才會變；連續變化的東西用 `draw.timer`／`draw.progress`。

宿主提供的推進管道（都是宿主的原生功能，不是腳本的）：

| 管道 | 作用 |
| --- | --- |
| app 內的工作階段畫面 | 下一步、切換狀態、結束 |
| `LiveActivityIntent`（捷徑、控制中心控制項、動作按鈕） | 「下一步」「結束」兩個意圖 |
| 背景任務 | 到 `endsAt` 之後盡力結束活動（時機由系統決定，未驗證） |

### 9.5 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| `view` 燃料 | 60 000／呈現位置 | 沿用 |
| 狀態 × 步數 | ≤ 6 × 8 | 沿用 |
| 繪圖指令／面積／字形 | 96／384 單位／64 | 沿用 |
| 單一清單 | ≤ 8 KiB | 推論：96 × 64 = 6 144，取到 8 KiB |
| 矩陣（最壞） | 48 × 7 = 336 份清單 ≈ 20 000 000 燃料（上限 24 000 000）、≤ 2 MiB | 推論：約 1 秒（未驗證）。只有目前狀態的 7 份必須在 `Activity.request` 之前烘完，其餘接著烘（§4.6） |
| payload | 估計 < 600 位元組 | 平台上限 4 KB |
| 圖片（點陣圖後備） | 每張不大於該呈現的像素尺寸 | 平台 |
| 時長 | `session.minutes` 1–480 | 平台：8 小時 |
| 轉場 | ≤ 2 秒，宿主固定 | 平台 |
| 同時進行的工作階段 | 1 個 | 推論：系統上限沒有公布；一個最不會出錯 |
| 更新頻率 | 只在使用者動作或結束時 `update` | 平台：本機更新的預算沒有公布；HIG 要求只在有新內容時更新 |
| 分享 | `MPT3-` ≤ 44 KiB | 沿用 |

### 9.6 生命週期

1. 使用者在 app 選元件、設長度 → 檢查 `areActivitiesEnabled`。
2. 烘矩陣 → 寫 App Group → `Activity.request`。
3. 執行中：系統自己更新計時與進度；使用者動作經意圖推進步數。
4. 結束：`activity.end`，預設讓它在鎖定畫面多留一下（平台預設最多 4 小時，宿主用 `.after` 設 15 分鐘）。
5. 8 小時到：系統強制結束。宿主不自動重開。

Always-On 顯示時沒有動畫；清單是靜態的，本來就沒有。

### 9.7 失敗行為

| 情況 | 使用者看到 |
| --- | --- |
| 少了任何一個必要 view | 匯入時 `E-TIR-004` |
| 使用者關了 Live Activity、或裝置已達上限 | 「開始」鈕旁顯示原因與前往設定的連結；不啟動 |
| 某一格烘焙時 `R-DRAW`／`R-AREA` | 超出的不畫；元件頁有警告 |
| 清單讀不到 | 該呈現退回宿主的預設樣式：貓 + 計時文字 |
| `expanded` 畫超出 120 pt | 被 `box` 裁掉 |
| 到時了但 app 沒有執行機會 | 倒數停在 0:00，系統標成過期；最晚 8 小時後消失 |
| 沒有動態島的 iPhone／iPad | 只有 `lock` 呈現（鎖定畫面與橫幅） |

### 9.8 平台對照與 Android Live Updates 對應

| 項目 | iOS | Android |
| --- | --- | --- |
| 系統介面 | Live Activity／動態島 | Live Update（升級的進行中通知）+ 狀態列晶片 |
| 自訂繪圖 | 五個呈現位置都可以畫（黑底、尺寸固定） | **不行**：「Must NOT have any customContentView」、不能 `setColorized` |
| 可用的工作階段 | 四種 | 只有 `focus`、`countdown` |
| 時長 | 8 小時 | 平台沒有對應的時長上限說明（未驗證） |
| 自我更新 | 計時文字、進度 | `setWhen`／chronometer、`ProgressStyle` |
| 互動 | 8.0 沒有腳本定義的按鈕；點擊開 app | 通知的標準動作鈕（下一步、結束），宿主提供 |
| 權限 | 使用者可逐 app 關閉 | `POST_PROMOTED_NOTIFICATIONS`；OEM 可加條件 |
| OEM 島（HyperOS、One UI Now Bar…） | — | 專有、要申請白名單，全部未驗證；8.0 不做 |
| 懸浮視窗仿島 | — | 牴觸「不得模仿系統功能」與無障礙 API 政策；**不做** |

Android 上，喵嗚程式的哪些部分會被用到：

| Live Update 欄位 | 來源 |
| --- | --- |
| 樣式 | `Notification.ProgressStyle`（Android 16+） |
| `contentTitle` | 目前狀態下 `expanded` view 的 `a11y(...)` 文字（已過安全閘門）；沒有就用元件名稱 |
| 進度 | `session.startedAt` → `session.endsAt` |
| 分段／點 | `session.steps` 段，目前在 `session.step` |
| 晶片文字 | 剩餘時間（chronometer）；晶片最寬 96 dp、7 個字元以內才顯示全文 |
| 小圖示 | `minimal` view 烘成的單色圖；通知小圖示能否用執行期點陣圖並出現在晶片上「未驗證」，不行就用 app 的固定圖示 |
| 顏色 | 不使用。Android 17 的語意色有固定意義（資訊／安全／注意／危險），不是佈景色 |
| `compactLeading`／`compactTrailing`／`expanded`／`lock` 的繪圖 | **用不到** |

商店文案不得宣稱 Android 上有「動態島」（「claim functionalities that are not possible to implement」）。

### 9.9 範例：Momo 專注鐘（T1）

```meow
@meow 8.0 for deco.island

cart {
  needs: cats draw kit session
  session: focus
  states: focus rest done
  steps: 4
}

kit {
  ink: #2B2A28 / #F2EEE6
  accent: #D98E5F / #F0A878
  deck: #F6F1E7 / #1B1F24
}

fn rounds(x0: num, y0: num) {
  for i in 0..session.steps {
    draw.circle(x0 + i * 14, y0, 4, i <= session.step ? kit.accent : alpha(kit.ink, 0.3))
  }
}

fn panel() {
  draw.cat("momo", session.state == "focus" ? "sit" : "loaf", 36, box.h / 2, 56)
  if session.state == "focus" {
    draw.text(L.focus, 74, 34, {size: 17, color: kit.ink, weight: "bold"})
  }
  if session.state == "rest" {
    draw.text(L.rest, 74, 34, {size: 17, color: kit.ink, weight: "bold"})
  }
  if session.state == "done" {
    draw.text(L.done, 74, 34, {size: 17, color: kit.ink, weight: "bold"})
    draw.cat("mimimo", "cheer", box.w - 40, box.h / 2, 48)
  } else {
    draw.timer(box.w - 16, 36, {until: session.endsAt, size: 22, color: kit.accent, align: "right"})
    draw.progress(74, 52, box.w - 90, 6, kit.accent, {from: session.startedAt, until: session.endsAt})
  }
  rounds(78, 78)
}

view compactLeading {
  draw.cat("momo", session.state == "rest" ? "loaf" : "sit", box.w / 2, box.h / 2, box.h - 6)
}

view compactTrailing {
  draw.timer(box.w - 2, box.h / 2, {until: session.endsAt, size: 13, color: kit.accent, align: "right", baseline: "middle"})
}

view minimal {
  draw.cat("momo", "sit", box.w / 2, box.h / 2, box.h - 4)
}

view expanded {
  panel()
  a11y(L.focus, {value: session.step + 1})
}

view lock {
  draw.clear(kit.deck)
  panel()
  a11y(L.focus, {value: session.step + 1})
}
```

- `session.state` 的型別是 `"focus" | "rest" | "done"`（由 `cart.states` 產生）；寫錯是 `E-TYP-006`。
- `session.steps` 是宿主常數 4，所以 `for i in 0..session.steps` 有界（`L§6.3`）。
- 顯示的詞用 `L.focus`／`L.rest`／`L.done`，三種語言都對；這個元件因此不需要 `text` 能力。第 1 版把英文寫死在畫面上。
- 矩陣：3 狀態 × 4 步 × 7 = 84 份清單。7 是 `compactLeading`、`compactTrailing`、`minimal`、窄版 `minimal`、`expanded`（都只有暗色），加上 `lock` 的亮、暗各一。
- 在 Android 上，這個元件會變成一則 `ProgressStyle` 的 Live Update：標題取 `a11y` 的文字（已在地化的「專注 2」），4 段進度，晶片顯示剩餘時間。上面的貓與版面都不會出現。

---

## 10. `deco.lock`：鎖定畫面

### 10.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `deco.lock`／`lock` |
| 最高層級 | T1 |
| 執行方式 | `BakeViews` |
| 能力 | `draw`、`kit`、`device`、`cats`、`text`、`clock`、`date`、`battery` |
| 事件 | 無 |
| view | `circular`、`rectangular`，與 `cart.sizes` 一致 |
| `cart` 鍵 | `needs`、`sizes`、`refresh`、`entries` |
| 座標空間 | `Box`（pt） |

### 10.2 執行方式與範圍

「鎖定畫面」在兩個平台上都不是一塊可以自由畫的區域。這個宿主只涵蓋**鎖定畫面上的小工具**：

- iOS：`accessoryCircular`、`accessoryRectangular`。時間軸機制與 §4.5 相同。
- `accessoryInline`（時鐘上方的一行字）8.0 不支援：系統只收文字，沒有東西可畫。
- 鎖定畫面的**桌布**屬於 `deco.wallpaper`（Android 用 `FLAG_LOCK`；iOS 匯出圖片）。
- 沒有任何平台允許第三方換掉鎖定畫面本身的介面。

### 10.3 資料來源

同 `deco.widget`。

### 10.4 繪製模式

iOS 鎖定畫面用 vibrant 模式：內容被去飽和。重播器因此**只用每個指令的 alpha 與明度**，顏色的色相會消失。作者應該用深淺和透明度做層次，不要靠顏色區分。

### 10.5 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| `view` 燃料 | 200 000 | 沿用 |
| 繪圖指令／面積／字形 | 128／384 單位／128 | 沿用 |
| 每天的項目數 | ≤ 24；F2／F3 預烘 7 天（§4.4） | 沿用（`L§17.3` 第 2 版已採用）。鎖定畫面小工具和主畫面小工具共用同一個重新載入預算；24 × 60 分鐘 = 一天 |
| `refresh` 預設 | `60min` | 推論：內容小、變化少 |
| 單一清單 | ≤ 8 KiB | 推論（128 × 64） |
| `box` | 圓形約 72 × 72、矩形約 160 × 72 | **未驗證**（不在先前的報告裡）；範例用比例定位 |

### 10.6 生命週期

同 §8.6 的 iOS 欄。使用者要自己長按鎖定畫面、進自訂模式把小工具加上去；app 只能教學，不能代勞。

### 10.7 失敗行為

同 §8.7。額外一條：使用者寫了 `inline` 是 `E-CRT-001`，訊息列出 `circular rectangular`。

### 10.8 平台對照

| 項目 | iOS | Android |
| --- | --- | --- |
| 鎖定畫面小工具 | 有，兩種家族 | Google 預告過（Android 16 QPR1 之後，約 4×3 格），**是否已在手機上線、哪些品牌有，未驗證** |
| 8.0 的做法 | 支援 | **不提供獨立的鎖定畫面元件**。若平台功能實機確認存在，一般的 `deco.widget` 預設就能被放上鎖定畫面，不需要另寫 |
| 色彩 | vibrant，去飽和 | — |
| 鎖定時的互動 | 無（8.0 沒有互動） | — |
| 鎖定畫面桌布 | 匯出圖片，手動設定 | `deco.wallpaper` 可分別套用到主畫面與鎖定畫面（API 36 的 `WallpaperDescription`） |

### 10.9 範例：電量環與日期（T1）

```meow
@meow 8.0 for deco.lock

cart {
  needs: battery cats date draw kit
  sizes: circular rectangular
  refresh: 60min
}

view circular {
  let c = box.w / 2
  draw.arc(c, c, c - 4, 0, 360deg, alpha(kit.ink, 0.25), {width: kit.stroke})
  draw.arc(c, c, c - 4, -90deg, -90deg + 360deg * battery.level, kit.ink, {width: kit.stroke})
  draw.cat("mimimo", battery.charging ? "cheer" : "sit", c, c + 2, box.w * 0.55)
  a11y(L.battery, {value: round(battery.level * 100)})
}

view rectangular {
  draw.cat("momo", "loaf", box.h / 2, box.h / 2, box.h * 0.8)
  draw.text(fmt("{}/{}", date.month, date.day), box.h + 6, box.h * 0.45, {size: 20, color: kit.ink, weight: "bold"})
  for d in 0..7 {
    let today = d == date.weekday - 1
    draw.circle(box.h + 10 + d * 11, box.h * 0.75, today ? 4 : 2.5, alpha(kit.ink, today ? 1 : 0.4))
  }
  a11y(L.today, {value: date.day})
}
```

新鮮度類別 F3。鎖定畫面是 vibrant 模式，所以範例只用 `kit.ink` 的深淺與透明度做層次，不靠色相。日期用數字模板 `fmt("{}/{}", …)`，不含字母，所以不需要 `text` 能力；無障礙描述用 `L.*`。

---

## 11. `deco.icon`：圖示

### 11.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `deco.icon`／`icon` |
| 最高層級 | T1 |
| 執行方式 | `BakeViews`，烘成點陣圖 |
| 能力 | `draw`、`kit`、`device`、`cats`、`text`、`clock`、`date`、`battery` |
| 事件 | 無 |
| view | 不具名的 `view` |
| `cart` 鍵 | `needs` |
| 座標空間 | `Fixed{108, 108}`；主體放在中央 66 × 66 的安全區 |

### 11.2 執行方式：一個程式、一整套圖示

一個圖示元件是一個「風格」：同一個 `view` 套到很多個 app 上。做法是**宿主掃描一個叫 `glyph` 的參數**：

- 元件宣告 `params { glyph: "phone" | "mail" | … = "phone" }`，型別必須是 §3.3 `Icon` 列舉的子集（含 `zzz` 等全部 31 個合法圖示名；非列舉或含 `Icon` 以外成員報 `E-TYP-006` 並附合法清單），最多 32 個值（超過報 `E-LIM-004`）。實際點陣圖烘焙屬 L3b；其他宿主或 `deco.icon` 上非 `glyph` 名字的參數不受此限制。
- 烘焙器對 `glyph` 的每個值烘一次（× 亮／暗 × 單色版）。
- 沒有宣告 `glyph` 參數的元件只烘一張（單一圖示）。
- 其他參數照常是使用者的滑桿，在烘焙時凍結。

這是對 `params` 的一個宿主層用法，`L§6.1` 第 2 版已經認可：宿主可以把指定名字的列舉參數當烘焙軸。`glyph` 不出現在使用者的滑桿頁。

`clock`／`date`／`battery` 雖然依 `L§8.2` 授予 `deco.*`，在這個宿主只會取到烘焙當下的值，之後不更新。Studio 對此給提醒。

### 11.3 輸出

| 輸出 | 規格 | 依據 |
| --- | --- | --- |
| iOS 主圖 | 1024 × 1024 PNG，不透明 | 推論：慣例尺寸 |
| iOS Web Clip 用 | ≤ 400 × 400、< 1 MB | 平台 |
| Android 前景／背景層 | 各 432 × 432 px（108 dp × 4）；view 裡第一個全幅指令當背景層，其餘當前景層 | 平台 |
| Android 單色層 | 用 alpha 烘成單色（主題圖示用） | 平台 |

### 11.4 資料來源

實質上只有 `kit.*` 和 `params`。

### 11.5 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| `view` 燃料 | 500 000／張 | 沿用。只烘一次，可以貴一點 |
| 繪圖指令／面積／字形 | 512／768 單位／16 | 沿用。字形少是刻意的：圖示上不該有字 |
| `glyph` 值 | ≤ 32 | 沿用（`L§17.3`）。32 × 3 張 × 500 000 = 48 000 000 燃料，約 2–3 秒（未驗證）；照 §4.5 的佇列分切片烘，先烘使用者正在預覽的那幾張 |
| 單一清單 | ≤ 32 KiB | 推論（§2.5 的上限） |
| 輸出 PNG | 每張 ≤ 1 MB | 平台：Web Clip 的限制，統一採用 |

### 11.6 生命週期

匯入 → 烘焙 → 在 app 內預覽整套 → 使用者匯出 → **使用者自己動手套用**。

### 11.7 失敗行為

| 情況 | 使用者看到 |
| --- | --- |
| `glyph` 的型別不是列舉，或含有 `Icon` 以外的值 | 匯入時 `E-TYP-006`，列出合法值 |
| `glyph` 的成員數超過 32 | 匯入時 `E-LIM-004` |
| 某一張烘焙 `R-DRAW`／`R-AREA` | 那一張少畫一些；預覽格上有警告標記 |
| 匯出的 PNG 超過 1 MB | 降解析度重出 |
| 圖示畫到安全區外 | Studio 預覽疊出安全區遮罩；不是錯誤 |

### 11.8 平台對照

這是整套佈景裡**兩個平台都最弱**的元件。

| 項目 | iOS | Android |
| --- | --- | --- |
| 換掉別的 app 的圖示 | 沒有 API | 沒有 API |
| 實際可行的路 | 捷徑的「加入主畫面」可以自選圖片，點了會經由捷徑開 app；是否仍有橫幅或跳轉動畫未驗證 | 釘選捷徑（系統會加上角標，體驗未驗證）；或匯出 PNG 給支援圖示包的第三方啟動器 |
| 圖示包 | — | 圖示包是「一個已安裝的 APK」的慣例；執行期產生的圖無法變成圖示包。8.0 不做 |
| 描述檔（Web Clip） | 技術上可行。**8.0 不做** | — |
| 系統外觀 | 使用者選的深色／透明／著色外觀會蓋過自訂圖片的效果（未驗證） | 主題圖示只對有單色層的 app 自己的圖示有效 |
| 要使用者做幾步 | 每個圖示都要手動建一次捷徑 | 每個圖示都要確認一次釘選 |

### 11.9 範例：紙感圖示組（T1）

```meow
@meow 8.0 for deco.icon

cart {
  needs: draw kit
}

params {
  glyph: "phone" | "mail" | "camera" | "music" | "map" | "notes" = "phone"
  halo: num = 0.18 in 0..0.4
}

view {
  draw.rect(0, 0, box.w, box.h, kit.deck, {to: kit.deck2, angle: 180deg})
  draw.circle(54, 54, 31, alpha(kit.accent, halo))
  draw.circle(54, 54, 31, kit.border, {outline: kit.stroke})
  draw.icon(glyph, 54, 54, 40, kit.ink)
  draw.icon("paw", 82, 84, 12, kit.accent)
}
```

- `glyph` 有 6 個值，烘 6 × 3 = 18 張。
- 第一個全幅 `draw.rect` 在 Android 變成背景層。
- `glyph` 是 `Icon` 的子集，直接傳給 `draw.icon`（`L§5.3` 的子集規則）。
- 外框寬度用 `kit.stroke`，不把線寬寫死成數字（寫死會得到 `W-KIT-002`）。

---

## 12. `deco.wallpaper`：桌布

### 12.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `deco.wallpaper`／`wallpaper` |
| 最高層級 | T2（Android 即時）；iOS 降級烘焙 |
| 執行方式 | `Live`，或 §4.7 的海報 |
| 能力 | `draw`、`kit`、`device`、`cats`、`time`、`rand`、`clock`、`date`、`battery`、`save` |
| **沒有** | `text`、`touch`、`sfx`、`haptic`、感測器（視差）、頁面捲動位移 |
| 事件 | `start`、`tick`、`pause`、`resume` |
| view | 不具名的 `view` |
| `cart` 鍵 | `needs`、`rate`、`poster`、`entries` |
| 座標空間 | `Box`（螢幕的 dp／pt） |

T0／T1 的桌布程式也合法（沒有 `state` 的靜態或只隨時鐘變的桌布）；Android 上它們只在分鐘改變時重畫。

### 12.2 執行方式

- **Android**：`WallpaperService` 引擎。VM 在 `HandlerThread` 上跑，繪圖清單用 `SurfaceHolder.lockHardwareCanvas()` 直接重播（API 26+），不另外配置全螢幕點陣圖。
- **iOS**：沒有第三方動態桌布的 API。主 app 跑海報（§4.7），用軟體光柵器輸出螢幕解析度的 PNG，存進「照片」，使用者自己到設定裡套用。主 app 裡仍然可以即時預覽。

`draw.shade` 在 Android API 33+ 是即時的 `RuntimeShader`；以下是烘一次的 96 × 64 貼圖（`L§10.5`）。`RuntimeShader` 在軟體 canvas 上的行為未驗證，所以必須用硬體 canvas。

### 12.3 資料來源

`clock`、`date`、`battery` 是被記錄的輸入：引擎在 `start` 與值改變時送事件。`time.*` 是固定 tick。`save`（結構化 `MSB1`，≤ 256 格）存在桌布行程的容器裡。沒有觸控、陀螺儀、頁面位移；選擇性的低通重力向量 `motion` 見 §2.1 與 `C§7.5`。

**文字。** 這個宿主沒有自由文字。能顯示的字只有：`draw.number`、數字模板的 `fmt`（`fmt("{:02}:{:02}", clock.hour, clock.minute)` 在這裡是對的，因為 Live 宿主每格重畫）、片語表 `L.*`。

### 12.4 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| 頻率 | ≤ 30；預設 12 | 沿用上限。預設取字景的 12 fps：桌布是長時間可見的東西 |
| `start`／`tick`／每事件 燃料 | 100 000／30 000／4 000 | 沿用 |
| `view` 燃料 | 40 000 | 沿用 |
| 狀態格 | 512 | 沿用 |
| 繪圖指令／面積／字形 | 384／384 單位（6 倍螢幕）／64 | 沿用 |
| `draw.shade` | 每個 view 最多 1 個，計入面積；每個元件最多 4 個不同的目標函式 | 沿用（`L§10.5`） |
| `save` | ≤ 32 欄位、≤ 256 格（`MSB1`） | 沿用（`L§17.3`） |
| 閃爍 | `L§16.4a` 的限制器，在 Rust 端、重播之前 | 沿用。用硬體 canvas 直接重播時沒有別的地方量亮度，所以限制器必須在產生清單的那一端 |
| **保留區**（`L§8.6` 第 11 點） | 桌布顯示在**鎖定畫面**時：字形類指令（`TEXT`、數字、`ICON`）整個不畫。顯示在**主畫面**時：字形類指令被裁出狀態列與導覽列的系統邊界（`WindowInsets`） | 推論。目的是讓桌布畫不出假的鎖定畫面時鐘、假通知、假狀態列。形狀、貓、sprite 不受影響；用形狀拼出來的假介面擋不住。引擎能否可靠地知道自己正顯示在鎖定畫面（`KeyguardManager.isKeyguardLocked`，或 API 36 的 `WallpaperDescription`）：未驗證；判斷不了時一律當成鎖定畫面 |
| 桌布行程裡的 VM | ≤ 3（桌布、桌寵、充電各一），各 ≤ 256 KiB | 推論：三個元件疊在同一個 surface 上（§13、§14） |
| 一格的總燃料上界 | 3 × (30 000 + 40 000) = 210 000 | 推論：約 10 ms（未驗證），12 fps 下有餘裕 |
| 閒置降頻 | 連續可見 30 秒後，若程式這一格沒有改狀態、`view` 也沒讀 `time.*`，停止重畫直到下一個事件 | 推論。平台只規定「只在可見時用 CPU」，省電節流必須由 app 自己做 |
| 省電模式／減少動態效果 | 停在目前這一格，送 `on pause` | 沿用（`L§8.6` 第 6 點） |
| iOS 海報 | `start` 100 000 + `tick` 30 000 × `poster` 格 + `view` 40 000；面積 768 | 沿用 |
| iOS 輸出 | 螢幕像素尺寸的 PNG，亮、暗各一 | 推論 |
| 最低系統 | 即時桌布 API 26；即時著色器 API 33 | 平台 |

### 12.5 生命週期（Android）

| 階段 | 發生什麼 |
| --- | --- |
| 套用 | app 開啟系統的動態桌布預覽，**使用者必須確認**，不能靜默套用 |
| `onCreateEngine` | 驗 MAC、結構驗證、`mpl_vm_create`，送 `start` |
| `onVisibilityChanged(true)` | `on resume`，開始 tick |
| `onVisibilityChanged(false)` | `on pause`，**立刻停止所有 CPU 活動** |
| 行程被收走 | `state` 遺失；下次從 `start` 開始；`save` 是上一次成功提交的值 |
| 主畫面與鎖定畫面 | API 36 起可以是兩個不同的元件（`WallpaperDescription`）；較舊的系統兩處共用一個 |
| 系統色 | 引擎用 kit 的顏色回報 `WallpaperColors`，讓系統的動態配色跟著佈景 |

### 12.6 失敗行為

| 情況 | 使用者看到 |
| --- | --- |
| `on tick` 燃料用盡 | 這一格回滾，畫面停一格 |
| 連續 3 次錯誤 | 引擎停止 VM，改畫元件的**海報**（靜態）。下次打開 app 時顯示卡片與修復提示。桌布上沒有任何錯誤文字 |
| `R-DRAW`／`R-AREA` | 超出的不畫 |
| 位元組碼驗證失敗 | 畫海報；沒有海報就畫 kit 底色 |
| 著色器編譯失敗或 API < 33 | 該填色改用烘一次的貼圖 |
| iOS | 沒有執行期；匯出失敗只會在 app 裡提示 |

### 12.7 平台對照

| 項目 | iOS | Android |
| --- | --- | --- |
| 動態桌布 | **沒有**；只有靜態圖 | 有 |
| 套用方式 | 使用者手動：照片 → 設為桌布。捷徑的「設定桌布」動作在目前系統上的行為未驗證 | 系統預覽畫面確認 |
| 著色器 | 匯出時用 CPU 後備烘進圖裡（96 × 64 放大，會糊） | API 33+ 即時 |
| 隨時間變化 | 不會。8.0 不做「多張圖 + 捷徑自動化輪播」 | 會 |
| 讀取使用者現在的桌布 | 不行 | 不行（Android 14 起丟 `SecurityException`） |
| Live Photo 桌布 | API 建立的 Live Photo 可能顯示「動態效果無法使用」，有未公開的條件。**不做** | — |
| 品牌差異 | — | 各家鎖定畫面對動態桌布的支援、觸控與位移事件的傳遞都未驗證 |

### 12.8 範例：螢火夜窗（T2）

```meow
@meow 8.0 for deco.wallpaper

cart {
  needs: cats clock draw kit rand time
  rate: 12
  poster: 60
}

struct Mote { x: num, y: num, drift: num, glow: num }

state {
  motes: list<Mote, 24>
}

fn haze(uv: vec2, time: num, accent: vec3) -> vec4 {
  let wave = sin(uv.x * 5.0 + time * 0.2) * 0.5 + 0.5
  let lift = smoothstep(0.0, 1.0, uv.y)
  return vec4(mix(accent, vec3(1.0), 0.4 * wave), 0.22 * lift)
}

on start {
  for i in 0..24 {
    state.motes.push({x: rand.next(), y: rand.next(), drift: rand.range(0.01, 0.04), glow: rand.next()})
  }
}

on tick {
  for m in state.motes {
    m.y -= m.drift * time.dt
    if m.y < -0.05 {
      m.y = 1.05
      m.x = rand.next()
    }
  }
}

view {
  let night = clock.hour < 6 || clock.hour >= 19
  draw.rect(0, 0, box.w, box.h, kit.deck, {to: kit.deck2, angle: 180deg})
  draw.shade(0, box.h * 0.5, box.w, box.h * 0.5, haze)
  for m in state.motes {
    let tw = 0.5 + 0.5 * sin(time.t * 1.3 + m.glow * 6.28)
    draw.circle(m.x * box.w, m.y * box.h, 2 + 2 * tw, alpha(kit.accent, night ? 0.25 + 0.5 * tw : 0.12))
  }
  draw.cat("mimimo", night ? "sleep" : "sit", box.w * 0.72, box.h * 0.86, 96)
}
```

- 狀態格：1 + 24 × 4 = 97（≤ 512）。繪圖指令最壞 1 + 1 + 24 + 1 = 27。
- 面積：全幅漸層 64 + 半幅著色 32 + 其餘 ≈ 125 單位（≤ 384）。
- `haze` 的參數名 `uv`、`time`、`accent` 取自 `draw.shade` 的輸入清單（`L§10.2`）；在這個函式裡 `time` 是 `num`，不是命名空間。
- `on start` 的 `push` 是在 `0..24` 的範圍迴圈裡，不是在迭代清單本身，所以合法。
- iOS：跑 60 格之後拍一張，匯出成圖；螢火不會動，貓的姿勢取決於匯出當下是白天還是晚上。
- 沒有文字、沒有 `a11y`：桌布不是無障礙元素（`W-A11Y-001` 只對畫布、小工具、動態島、鎖定畫面的 view 發出）。

---

## 13. `deco.charge`：充電動畫

### 13.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `deco.charge`／`charge` |
| 最高層級 | T2／降級烘焙 |
| 執行方式 | `Live`，或 §4.7 的海報序列 |
| 能力 | 同 `deco.wallpaper`（有 `save`，沒有 `text`、`touch`、`sfx`、`haptic`） |
| 事件 | `start`、`tick`、`pause`、`resume` |
| view | 不具名的 `view` |
| `cart` 鍵 | `needs`、`rate`、`poster`、`entries` |
| 座標空間 | `Box`（全螢幕） |

### 13.2 執行方式

兩個平台都**沒有**「接上電源時讓第三方播放全螢幕動畫」的正規介面。

- **Android**：充電場景是**自家動態桌布引擎裡的一層**。引擎在執行期註冊電源接收器（資訊清單裡註冊無效）。接上電源且桌布可見時，引擎建立充電元件的 VM，把它的清單疊在桌布上，播一段時間後收掉。
  - 前提：使用者正在用喵嗚的動態桌布。沒有的話，充電動畫只能在 app 裡預覽。
  - 桌布行程能否可靠地收到電源事件、在主畫面與鎖定畫面都能播，是推論，**未驗證**。
  - 8.0 **不用**懸浮視窗（`SYSTEM_ALERT_WINDOW`）、全螢幕 intent 或常駐前景服務：前兩者需要特殊授權，後者牴觸「只在必要時執行」。
- **iOS**：找不到專用的 API（未驗證）。三個出口：
  1. 主 app 內即時播放（VM 在 app 裡跑，和畫布播放器同一套）。使用者可以自己建一個「接上電源 → 打開喵撲」的捷徑自動化；這在目前系統上的行為未驗證。
  2. `deco.island` 的 `session: charge`（另一個元件，§9.3）。
  3. 海報序列，給小工具用。

### 13.3 資料來源

`battery.level`、`battery.charging`，加上 `time`、`rand`、`clock`、`date`、`save`。

### 13.4 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| 頻率 | ≤ 30；預設 24（§2.3 的表） | 沿用上限。動畫短，可以比桌布流暢 |
| 燃料、狀態格、繪圖指令、面積、字形 | 同 §12.4 | 沿用（同一列） |
| 播放長度（Android） | 接上電源後最多 12 秒，然後淡出並 `mpl_vm_free` | 推論：充電時螢幕通常很快就關；「只在可見時用 CPU」 |
| 重播冷卻 | 60 秒內再次接上不重播 | 推論：接觸不良時避免閃爍 |
| 聲音與觸覺 | 沒有 | 沿用。理由：桌布行程會在沒有使用者手勢的時候出聲或震動（手機在口袋裡、鎖定時），而且沒有對應的設定可以服從 |
| 保留區與閃爍 | 同 §12.4 | 充電層疊在桌布上，受同樣的限制 |

### 13.5 生命週期（Android）

接上電源 → 桌布可見？→ 建立 VM、`start` → 每格 `tick` + `view`，疊在桌布上 → 12 秒或拔掉電源 → `pause` → 淡出 → 釋放。螢幕關閉時立刻釋放。

### 13.6 失敗行為

| 情況 | 使用者看到 |
| --- | --- |
| 沒有使用喵嗚桌布（Android） | 充電時什麼都不發生；元件頁說明原因 |
| 引擎沒收到電源事件（品牌的背景限制） | 同上；未驗證有多常見 |
| 執行期錯誤連續 3 次 | 充電層立刻收掉，露出桌布；下次開 app 顯示卡片 |
| 省電模式／減少動態效果 | 不播動畫，只短暫顯示海報後淡出 |
| iOS 捷徑自動化沒設定 | 只有 app 內預覽 |

### 13.7 平台對照

| 項目 | iOS | Android |
| --- | --- | --- |
| 系統層的充電動畫 | 沒有介面 | 沒有正規介面；借用自家桌布引擎 |
| 鎖定畫面上播放 | 不行（除了動態島／Live Activity） | 取決於品牌是否在鎖定畫面顯示動態桌布，未驗證；品牌自己的充電動畫可能蓋在上面 |
| 自動觸發 | 使用者自建的捷徑自動化，未驗證 | 引擎內的執行期接收器，未驗證 |
| 聲音 | 沒有 | 沒有 |
| 誠實的定位 | 「在 app 裡看的充電場景」+ 動態島工作階段 | 「桌布上的充電場景」 |

### 13.8 範例：氣泡水箱（T2）

```meow
@meow 8.0 for deco.charge

cart {
  needs: battery cats draw kit rand time
  rate: 24
  poster: 48
}

struct Bubble { x: num, y: num, r: num }

state {
  fill: num = 0
  bubbles: list<Bubble, 12>
}

on start {
  state.fill = 0
}

on tick {
  state.fill += (battery.level - state.fill) * min(1, 2 * time.dt)
  if battery.charging && time.every(0.5) {
    state.bubbles.push({x: rand.range(0.38, 0.62), y: 0, r: rand.range(2, 5)})
  }
  for b in state.bubbles {
    b.y += 0.25 * time.dt
    if b.y > state.fill {
      state.bubbles.remove(b)
    }
  }
}

view {
  let tw = box.w * 0.36
  let th = box.h * 0.42
  let tx = (box.w - tw) / 2
  let ty = box.h * 0.26
  draw.clear(kit.deck)
  draw.rrect(tx, ty, tw, th, kit.radius, alpha(kit.ink, 0.08))
  draw.rrect(tx, ty + th * (1 - state.fill), tw, th * state.fill, kit.radius, kit.accent)
  for b in state.bubbles {
    draw.circle(b.x * box.w, ty + th * (1 - b.y), b.r, alpha(kit.pillText, 0.7))
  }
  draw.rrect(tx, ty, tw, th, kit.radius, kit.border, {outline: kit.stroke})
  draw.text(fmt("{}%", round(battery.level * 100)), box.w / 2, ty + th + 44, {size: 34, color: kit.ink, align: "center"})
  draw.cat("momo", battery.level >= 1 ? "cheer" : "sit", box.w / 2, ty - 40, 80)
}
```

- 狀態格：1 + (1 + 12 × 3) = 38。繪圖指令的靜態上界 1 + 2 + 12 + 1 + 1 + 1 = 18。
- 面積：`clear` 64 + 水箱三次各約 10 + 其餘 ≈ 100 單位。
- 沒有聲音：8.0 的 `deco.*` 沒有 `sfx`。
- 百分比用數字模板 `fmt("{}%", …)`：模板裡只有佔位符和 `%`，不需要 `text` 能力。在鎖定畫面上這個數字不會被畫出來（§12.4 的保留區）。

### 13.9 已知不足

沒有 `sfx`：接上電源沒有音效（理由在 §13.4）。第 2 版起有 `save`，程式可以記住「上次充到哪」。

---

## 14. `deco.pet`：桌寵

### 14.1 設定檔

| 欄位 | 值 |
| --- | --- |
| id／別名 | `deco.pet`／`pet` |
| 最高層級 | T2／降級烘焙 |
| 執行方式 | `Live`，或 §4.7 的海報序列 |
| 能力 | 同 `deco.wallpaper`，另加 `touch`（只有 Android、只有點一下） |
| 事件 | `start`、`tick`、`pause`、`resume`、`touch(t)`（Android） |
| view | 不具名的 `view` |
| `cart` 鍵 | `needs`、`rate`、`poster`、`entries` |
| 座標空間 | `Box`：寬 = 螢幕寬，高 = 120（「寵物帶」） |

### 14.2 執行方式

- **Android**：桌寵是自家動態桌布引擎裡**最上面的一層**，畫在螢幕底部一條 120 dp 高的帶子裡（位置由使用者在 app 裡選：底部或 dock 上方）。有自己的 VM。
  - 前提同充電動畫：使用者要用喵嗚的動態桌布。
  - 8.0 **不做**懸浮在其他 app 上面的桌寵：那需要 `SYSTEM_ALERT_WINDOW`，而且容易被視為干擾或模仿系統。
- **iOS**：沒有能讓東西在主畫面上走動的介面。出口是海報序列（`cart.entries` 最多 8 張）：
  - 放進小工具：宿主把這 N 張當成一天的時間軸項目輪流顯示。
  - 放進動態島：搭配一個 `session: outing` 的島元件（另一個檔案）。
  - 主 app 內即時播放。

### 14.3 資料來源

`time`、`rand`、`clock`（決定作息）、`date`、`battery`、`save`。

**摸得到（Android）。** 使用者點了主畫面的空白處、而且落點在寵物帶裡時，啟動器會把 `WallpaperManager.COMMAND_TAP` 送給桌布引擎；引擎把它變成一個 `on touch(t)`：`t.id` = 0、`t.phase` = `"down"`、`t.x`／`t.y` 是寵物帶內的座標，量化到 4 單位。限制：

- 只有「點一下」。沒有 `move`、沒有 `up`、沒有多指、沒有 `touch.*` 輪詢。
- 只在主畫面。鎖定畫面上不送（鎖定畫面上可點的東西是假 PIN 盤的材料）。
- 每秒最多 4 個事件，每個事件 4 000 燃料。
- 哪些啟動器會送 `COMMAND_TAP`、落點是否準確：未驗證。收不到時桌寵只是不會回應，程式必須照常能看。
- iOS 上這個事件不會發生（iOS 的桌寵是烘好的姿勢序列）。

**記得（兩個平台）。** `save` 是結構化的 `MSB1`（≤ 256 格），可以記被摸了幾次、上次的心情。它存在桌布行程（Android）或主 app（iOS 的 app 內播放）的容器裡，兩邊不同步。

這和既有的官方桌寵（`mp_desk_*`／`mp_pets_*`，有持久狀態，`meowpuut.h:372, 506-547`）仍然是兩個獨立的東西。喵嗚的桌寵是「會動、摸了有反應的裝飾」，不是養成系統。

### 14.4 預算

| 項目 | 值 | 依據 |
| --- | --- | --- |
| 頻率 | ≤ 30；預設 12 | 沿用上限 |
| 燃料、狀態格、繪圖指令、字形 | 同 §12.4 | 沿用 |
| 面積 | 384 單位，以**寵物帶**的面積為基準（不是全螢幕） | 沿用；帶子約是螢幕的 1/7，實際像素成本更低 |
| 繪圖範圍 | 裁切到寵物帶；畫不到狀態列、導覽列、dock 圖示的位置。鎖定畫面上字形類指令不畫（同 §12.4） | 推論：避免蓋住或模仿系統介面 |
| `save`／觸控 | ≤ 256 格（`MSB1`）／每秒 ≤ 4 個點擊事件 | 沿用；推論 |
| 海報序列（iOS） | ≤ 8 張 | 推論（§4.7） |
| 閒置降頻 | 同 §12.4 | 推論 |

### 14.5 生命週期

同 §12.5。桌布、桌寵、充電三個 VM 各自獨立：一個出錯被停，不影響另外兩個。

### 14.6 失敗行為

| 情況 | 使用者看到 |
| --- | --- |
| 連續 3 次錯誤 | 桌寵層消失（不是停在原地：一隻不動的貓比沒有更怪）；下次開 app 顯示卡片 |
| 沒有使用喵嗚桌布（Android） | 沒有桌寵；元件頁說明 |
| 行程重啟 | 桌寵從 `start` 重新開始，位置和心情重設；`save` 裡的值還在 |
| iOS | 小工具上是靜態姿勢輪替；沒有執行期失敗 |

### 14.7 平台對照

| 項目 | iOS | Android |
| --- | --- | --- |
| 會走動的桌寵 | 沒有；只有 app 內 | 有，限自家動態桌布 |
| 系統介面上的樣子 | 小工具裡的姿勢序列；動態島的 `outing` | 桌布上的一層 |
| 互動 | 沒有（只有 app 內） | 點一下（主畫面、寵物帶內；未驗證各家啟動器） |
| 記憶 | 只在 app 內播放時有 `save` | `save`，≤ 256 格（`MSB1`） |
| 懸浮在其他 app 上 | 不可能 | 不做 |

### 14.8 範例：散步的 Momo（T2）

```meow
@meow 8.0 for deco.pet

cart {
  needs: cats clock draw kit rand save time touch
  rate: 12
  poster: 36
  entries: 6
}

let PACE = 0.06

save { pats: num = 0 }

state {
  mood: "walk" | "sit" | "sleep" | "cheer" = "sit"
  x: num = 0.5
  facing: num = 1
  until: num = 0
}

fn isNight() -> bool {
  return clock.hour >= 22 || clock.hour < 7
}

on start {
  state.x = rand.range(0.2, 0.8)
  state.until = 2
}

// Android：使用者點了寵物帶。iOS 上這個事件不會發生。
on touch(t) {
  state.mood = "cheer"
  state.until = time.t + 2
  save.pats += 1
}

on tick {
  if state.mood == "cheer" && time.t < state.until {
    return
  }
  if isNight() {
    state.mood = "sleep"
    return
  }
  if time.t >= state.until {
    state.mood = rand.chance(0.6) ? "walk" : "sit"
    state.facing = rand.chance(0.5) ? 1 : -1
    state.until = time.t + rand.range(3, 9)
  }
  if state.mood == "walk" {
    state.x += state.facing * PACE * time.dt
    if state.x < 0.1 {
      state.x = 0.1
      state.facing = 1
    }
    if state.x > 0.9 {
      state.x = 0.9
      state.facing = -1
    }
  }
}

view {
  let px = state.x * box.w
  let hop = state.mood == "walk" ? abs(sin(time.t * 6)) * 3 : 0
  draw.ellipse(px, box.h - 10, 26, 5, alpha(kit.ink, 0.18))
  draw.cat("momo", state.mood, px, box.h - 44 - hop, 72, {flipX: state.facing < 0})
  if state.mood == "sleep" {
    draw.icon("zzz", px + 30, box.h - 88, 18, kit.inkSoft)
  }
  if state.mood == "cheer" {
    draw.icon("heart", px + 30, box.h - 88, 16, kit.accent)
    draw.number(save.pats, px + 44, box.h - 82, {size: 12, color: kit.inkSoft})
  }
}
```

- 狀態格 4；`save` 1 個。繪圖指令的靜態上界 1 + 1 + 1 + 2 = 5（兩個 `if` 各自獨立，相加）。
- `state.mood` 的型別 `"walk" | "sit" | "sleep" | "cheer"` 是 `Pose` 的子集，直接傳給 `draw.cat`（`L§5.3`）。
- `on` 處理器裡不能讀 `box.*`（它屬於 `draw`，只在 view），所以位置存成 0–1 的比例。
- 被摸的時候歡呼兩秒、`save.pats` 加一；`view` 讀 `save.pats` 不算寫入。
- 沒有文字。桌寵不是無障礙元素，所以沒有 `a11y`。
- iOS：`entries: 6` 在 36 格裡取 6 張；沒有觸控事件，所以海報序列裡不會出現歡呼的姿勢。

### 14.9 已知不足

第 1 版的桌寵「摸不到、不記事、不發聲」，審查認為這是離使用者期待最遠的地方，而且不給的理由對 `save` 與點擊並不成立。第 2 版給了 `save` 與 Android 的點擊。仍然沒有的：聲音與觸覺（理由在 §13.4）；iOS 上的任何即時互動（平台沒有介面）；拖曳、長按（`COMMAND_TAP` 只有點一下）。

---

## 15. `kit`、token 注入與元件獨立規則

### 15.1 `kit` 宿主

| 欄位 | 值 |
| --- | --- |
| id | `kit`（沒有別名） |
| 最高層級 | T0 |
| 內容 | **嚴格只含單一 `kit { }` 區塊**；缺少 `kit`（報於檔頭）、重複 `kit`、`cart`、主題區塊或任何程式層項目一律報 `E-TIR-001` |
| 檔名 | `kit.meow` |

```meow
@meow 8.0 for kit

kit {
  deck: #F6F1E7 / #1B1F24
  deck2: #ECE4D4 / #14171B
  bar: #EFE8DA / #20252B
  ink: #2B2A28 / #ECE7DC
  inkSoft: #6B6862 / #A9A397
  pill: #D98E5F / #F0A878
  pill2: #C97B4C / #E19566
  pillText: #FFF8EF / #1B1F24
  accent: #D98E5F / #F0A878
  accent2: #6E9C8F / #8FC1B2
  key: #FBF7EE / #262B31
  keyUtil: #E6DECD / #1E2328
  keyText: #2B2A28 / #ECE7DC
  border: #CFC5B1 / #3A4048
  radius: 22pt
  stroke: 1pt
  material: enamel
  motif: pawSeal
  font: rounded
}
```

只能出現 `L§9.3` 表裡的名字（`kit.dark` 是唯讀的，不能寫在區塊裡）。kit 管的是顏色、圓角、線寬、字型；間距、字級比例、陰影、動態曲線不在 8.0 的 kit 範圍內（`L§9.3`），各自產生的元件在版面節奏上不會自動一致。

### 15.2 token 怎麼進到程式

| 執行方式 | 注入時機 | 之後 kit 改了怎麼辦 |
| --- | --- | --- |
| `BakeTheme` | 鍵盤主題**自己就是** kit 的來源：它降階／烘好的靜態調色盤經 `host::kit_map` 對成 `kit.*`，供畫布和（共用時）Nyadeco（喵扮）使用 | 重烘主題 |
| `BakeViews` | 烘焙時，`MPLEnv` 帶已解析的顏色（亮、暗各一次），直接寫進繪圖清單 | **全部重烘**（§4.8 的快取鍵含 kit 雜湊） |
| `Live` | `mpl_vm_create` 與每次 `mpl_vm_step`／`mpl_vm_view` 的 `MPLEnv`；進入處理器或 view 時拍快照 | 下一格生效，不用重啟 VM |
| 著色器 | `kit.*` 顏色變成 uniform（`L§10.2`） | 下一格生效 |
| LLM 提示 | `mpl_prompt(host, kit_json)` 把目前 kit 的角色名和色值印進提示模板，讓外部 AI 知道有哪些角色可用 | 重新產生提示 |

解析順序照 `L§9.3`：作用中的 kit → 元件自己的 `kit { }` 後備值 → 內建預設。

兩條安全規則：

1. **kit 值只能來自靜態、烘好的資料**，絕不能來自任何打字衍生的東西（`L§9.3`）。鍵盤畫布拿到的是主題的靜態調色盤，不是著色器的即時輸出。
2. 外觀切換（亮／暗）是 kit 的一部分：`scheme` 顏色在讀取時解析。`BakeViews` 宿主因此每個外觀各烘一份。

### 15.3 元件獨立規則（規範）

Nyadeco（喵扮）的每個元件是**分開**請外部 AI 產生的。以下規則保證它們可以各自產生、各自替換、各自失敗。

| # | 規則 | 理由 |
| --- | --- | --- |
| I-1 | 一個 `.meow` 檔 = 一個元件 = 一個宿主。沒有 `import`，不能引用別的元件的名字、狀態、sprite 或函式 | `L§9.1` |
| I-2 | 元件之間**唯一**的共享是 `kit.*` 的角色名 | 協調靠角色，不靠寫死的色碼 |
| I-3 | 每個元件在**沒有** `kit.meow` 的情況下也必須能安裝、能顯示（用自己的 `kit { }` 後備值或內建預設） | 可以單獨分享一個小工具 |
| I-4 | 元件各有自己的 id（內容雜湊）、分享碼、烘焙快取、VM、錯誤計數 | 換掉一個不影響其他 |
| I-5 | 一個元件失敗（匯入被拒、執行期被停、烘焙失敗）不得讓同一套佈景的其他元件停用 | §2.6 |
| I-6 | `kit.meow` 永遠沒有程式碼（T0）。一套佈景的清單只是「`kit.meow` + 元件 id 的列表」 | 清單不會成為第二種腳本；分享碼裝得下 |
| I-7 | 換 kit 不需要重新產生元件；換元件不需要重新產生 kit | 佈景可以混搭 |
| I-8 | 元件不得假設另一個元件存在。充電層和桌寵層疊在桌布上，但它們不知道底下是什麼 | 每層各自裁切、各自計費 |
| I-9 | `deco.*` 元件在 `kit { }` 區塊以外寫顏色字面量，或把圓角、線寬寫成數字字面量，檢查器給警告 **`W-KIT-002`**（不擋匯入），訊息建議最接近的 `kit.*` 角色。「kit 遵循率」（沒有 `W-KIT-002` 的元件比例）是提示模板的評測指標，目標 ≥ 80%（`AI_PROMPTS.md` §11） | 第 1 版只有 Studio 的提醒，沒有診斷也沒有量測，協調機制等於沒有被執行。sprite 的調色盤則**必須**是 `kit.*`（`L§9.4`） |
| I-10 | 產生某個元件的提示模板只包含：語法卡、該宿主的 API 與預算、**1 個**該宿主的範例、目前 kit 的角色表。不包含其他元件的原始碼 | 各自產生的前提。範例數與 `AI_PROMPTS.md` D-103 一致（第 1 版這裡寫 2–3 個，會超過提示的長度目標；評測顯示需要時再加第二個） |

一套佈景裡可以有同一種宿主的多個元件（兩個不同的小工具）；上限見 §2.5。

---

## 17. 驗收（本文相關的測試）

沿用 `L§18`，另加下表。

| # | 測試 | 不變量 |
| --- | --- | --- |
| H1 | 宿主表快照 | `HostProfile` 表與本文 §2.1–2.4 的表一致；任何更動要同步改文件 |
| H2 | 授予矩陣 | `L§18` 測試 9；另外檢查：沒有任何 `deco.*` 宿主拿到 `pads`／`sfx`／`haptic`；`touch` 只有 `deco.pet`；`text` 只有四個烘焙宿主；`save` 只有三個 Live 宿主 |
| H3 | 本文範例 | §5.9–§15.1 的每個範例通過真正的檢查器，並落在該宿主的預算內。**L1 實測**：全部 11 個範例已通過 L1 Rust 前端檢查與格式化不動點（§10.9 與 §13.8 已改用 `kit.stroke` 以消除 `W-KIT-002`；見 `crates/meowpuut-script/tests/corpus/RESULTS.md`）；執行期與實機預算仍待 L3a–L4b |
| H4 | 新鮮度分類 | 對一組程式檢查推斷出的 F0–F3 類別 |
| H5 | 時間軸 | 給定 `refresh`／`entries`，產生的項目間隔 ≥ 5 分鐘，每天 ≤ 48 個；F2 元件預烘 7 天，模擬「7 天不開 app」時每天的日期都正確 |
| H6 | 動態島 payload | 任何元件的 attributes + content state 序列化後 < 1 KB（平台上限 4 KB） |
| H7 | 矩陣大小 | 最壞情況的元件烘出的 `views/` ≤ 2 MiB（點陣圖後備 ≤ 8 MiB）、清單數 ≤ 672，否則烘焙器正確降級 |
| H8 | Android 點陣圖 | 任何尺寸組合的小工具更新 ≤ 3 × 螢幕寬 × 高位元組 |
| H9 | 元件獨立 | 一套佈景裡刪掉或弄壞任一個元件，其餘元件的烘焙結果逐位元組不變 |
| H10 | 實機（L3a 出口） | 繪圖清單能否在 WidgetKit／Live Activity 內重播；Live Activity 能否讀 App Group 的清單；擴充套件記憶體峰值。結果記入決策記錄 |
| H11 | 實機（L4b 出口） | Android 桌布引擎的電源事件與鎖定畫面行為；`COMMAND_TAP` 在常見啟動器上是否送達；引擎能否判斷自己在鎖定畫面 |
| H12 | 保留規則（烘焙宿主） | 動態島 compact／minimal 裡的橘、綠小圓點得到 `E-SAF-005`；用相鄰字面量拼出被擋的詞得到 `E-SAF-003` |
| H13 | 保留區（Live 宿主） | 桌布在鎖定畫面上不畫任何字形類指令；在主畫面上字形類指令不進入狀態列與導覽列的邊界；桌寵的繪圖不超出寵物帶；鎖定畫面上不送 `touch` |
| H14 | 硬安全否定測試 | §2.7 的每一項擴充能力各有一個否定測試：`typing_signals` 宿主拿到 `motion`／`save`／`particles`／`time` 時編譯期失敗；`MPLEvent` 結構沒有可攜帶按鍵身分的欄位（結構大小與欄位快照）；VM 指令表沒有 I/O 指令；遊樂場 Worker 沒有 `fetch` 等全域 |
| H15 | 擴充授予矩陣 | §2.1 的 `asset`／`particles`／`motion` 列與 `web.playground` 欄和 `L§8.2` 的授予欄一致；`L§17.3a` 的每個上限都有一個超限語料 |
| H16 | 遊樂場一致 | `C§17` 三個範例與每個宿主一個範例在 `web.playground` 模擬模式下的 `MDL1` 位元組與原生端相同；WebGPU 重播與 Rust 參考重播在容差內 |
| H17 | 傳播閘門與封鎖降級（§2.8） | 損毀簽章（`E-PKG-003`）、已撤銷 `share_id` 與命中 `content_hash`／`struct_hash`（含 `sprite` 改色變體，`E-SAF-007`）之分享皆被拒收並回傳固定繁體中文診斷；純調色盤 T0 主題不因 `struct_hash` 誤封鎖；已安裝元件命中新同步封鎖清單時清除 `save`、系統擴充套件靜默退回安全主題／海報且不畫診斷文字；檢舉酬載不含輸入日誌與 `save`；iOS 二進位與 UI 零外部網址、零 QR、零購買字樣 |

---

## 18. `web.playground`：官網遊樂場

### 18.1 設定檔

| 欄位 | 值 |
| --- | --- |
| 宿主 id | `web.playground`（檔頭 `@meow 8.0 for web.playground`；別名 `playground`、`web`） |
| 層級上限 | T2 |
| 執行方式 | `Live`：`meowpuut-script-wasm` 內的同一份 Rust 前端與 `MBC1` VM；`MDL1` 由 WebGPU 重播器畫（瀏覽器沒有 WebGPU 時用 WebGL2；兩者都是 GPU。沒有可用 GPU 時顯示海報與「此瀏覽器無法播放」，不用 CPU 光柵） |
| 預算 | `L§17.3` 的 `web.playground` 列；`L§17.3a` |
| 能力 | §2.1 的 `web.playground` 欄 |

### 18.2 兩種模式

1. **模擬模式**（預設）：檔頭是其他宿主（`for keyboard.canvas`、`for deco.widget`…）的程式，遊樂場**套用被模擬宿主的設定檔、能力、預算、座標空間與 view 名稱**，讓網站產生器與使用者在出貨前看到與裝置一致的結果。烘焙宿主用遊樂場的時間軸滑桿逐項顯示；資料能力（`battery`、`session`、`clock`、`date`）由模擬面板給值，並被記錄成環境輸入（`L§15`）。`keyboard.theme` 顯示鍵盤預覽與著色器（L2 之後由著色器發射器加 WGSL 目標）。
2. **原生模式**：檔頭寫 `for web.playground` 的程式，320 × 160 畫布、`pads` 版面 `keys`，輸入照 `C§7.3` 的路由表（Pointer Events 與 QWERTY 位置映射）。

### 18.3 安全規則

- VM 在 Web Worker 裡跑，只和頁面交換 `MPLEvent`、`MDL1` 與 `MPLStepOut`；腳本沒有任何 DOM、`fetch`、`WebSocket`、`postMessage`、`localStorage` 的存取（硬不變量 3）。
- `asset.image`：使用者以 `<input type="file">` 挑圖，在瀏覽器內重新編碼成 PNG、去中繼資料、算 SHA-256，存在該站的 IndexedDB；不上傳。只有使用者按「分享」時，圖片才隨 `.meowcart` 送到伺服器並過 §2.8 的圖片審查。
- `save`：`MSB1` 存在 IndexedDB，金鑰是 `crypto.subtle` 產生的不可匯出 HMAC 金鑰。
- `motion`：`DeviceOrientationEvent`，iOS Safari 需使用者手勢授權；預設關閉。`haptic`：`navigator.vibrate`，不支援時無作用。
- 程式碼編輯器的內容永遠不是腳本的輸入；頁面上沒有任何輸入框的值會進 VM。

### 18.4 平台對照

| 項目 | 實作 |
| --- | --- |
| VM | `meowpuut-script-wasm`（wasm32），Web Worker |
| 重播 | WebGPU（實例化粒子、ping-pong 混合）；WebGL2 後備 |
| 聲音 | Web Audio `AudioWorklet` 播 `mpl_fx_pcm` 的樣本；第一次互動後才解鎖音訊 |
| 觸覺 | `navigator.vibrate` |
| 存檔 | IndexedDB |
| 圖片 | `createImageBitmap` 解碼 → GPU 紋理 |

## 附錄 A　本文綁定的名字

`LANGUAGE.md` 附錄 A 的名字全部照用。以下是本文**新增**的。

| 類別 | 值 |
| --- | --- |
| 具名 view | 小工具 `small`、`medium`、`large`；動態島 `compactLeading`、`compactTrailing`、`minimal`、`expanded`、`lock`；鎖定畫面 `circular`、`rectangular` |
| `cart` 值域 | `rate` 的預設（畫布 30、桌布 12、桌寵 12、充電 24）；`pads` 引用 `CANVAS.md` §6.2；`sizes`（見上）；`refresh: 5min\|15min\|30min\|60min\|180min\|daily`；`entries`：每天 1–48（`deco.lock` ≤ 24；降級烘焙 1–8）；`session: focus\|countdown\|charge\|outing`；`states`: 1–6 個識別字；`steps: 1–8` |
| 繪圖（唯一定義，§3.1） | `draw.clear`、`rect`、`rrect`、`circle`、`ellipse`、`line`、`tri`、`poly`、`arc`、`text`、`number`、`textWidth`、`sprite`、`cat`、`icon`、`shade(x, y, w, h, f)`、`push`、`pop`、`translate`、`rotate`、`scale`、`alpha`、`clip`；`a11y(t, {value})`；`box.w`、`box.h` |
| 自我更新 | `draw.clock`、`draw.timer`、`draw.progress` |
| 選項欄位 | `outline`、`to`、`angle`、`width`、`size`、`color`、`align`、`baseline`、`weight`、`scale`、`rot`、`flipX`、`format`、`from`、`until`、`value` |
| 資料 | `clock.hour`、`minute`、`dayFrac`、`at()`；`date.year`、`month`、`day`、`weekday`、`dayOfYear`；`battery.level`、`charging`；`session.state`、`step`、`steps`、`kind`、`startedAt`、`endsAt`、`minutes` |
| 輸入 | 畫布的定義在 `CANVAS.md` §6–§7；`deco.pet` 的 `touch(t)`（Android、只有 `"down"`） |
| 動作 | 定義在 `CANVAS.md` §9：`sfx.play`、`sfx.note`、`sfx.synth`、`haptic.tap`、`haptic.pattern` |
| 列舉（唯一定義，§3.3） | `Cat`（2）、`Pose`（13：`sit walk run sleep loaf stretch blink puff glide tumble cheer sad peek`）、`Icon`（31）；`Sound`、`Haptic` 定義在 `CANVAS.md` §9.2 |
| 片語（唯一定義，§3.4） | `L.ready tapToStart tapToRetry go paused gameOver win score best level new playAnyKey drawHere battery charging focus rest done today cat` |
| 保留規則 | 桌布與桌寵的保留區（§12.4）；動態島的指示燈規則 `E-SAF-005`（§9.2） |
| 座標空間 | `keyboard.canvas` 320 × 160；`deco.icon` 108 × 108（安全區 66 × 66）；`deco.pet` 高 120；動態島 `expanded`／`lock` 高 120 |
| 新鮮度類別 | F0 靜止、F1 日循環、F2 日期、F3 快照 |
| 檔案 | `views/<view>.<軸>.<l\|d\|m>.mdl`、`views/index.json`、`views/frame.eNN.*.mdl`、`poster.mdl` |
| 新增的預算 | 見附錄 C |
| 圖示烘焙軸 | 名為 `glyph` 的參數 |
| 元件獨立規則 | I-1 … I-10 |
| 測試編號 | H1 … H16 |
| 擴充能力 | 宿主 `web.playground`（§18）；能力 `asset`、`particles`、`motion` 的授予（§2.1）；硬安全不變量表（§2.7） |

## 附錄 C　本文新增的預算（全部未驗證）

| 項目 | 值 |
| --- | --- |
| 單一 `.mdl` | 指令上限 × 64 位元組，取到 4 KiB 倍數，最多 32 KiB（小工具 16、動態島 8、鎖定畫面 8、圖示 32、畫布緩衝 24 KiB） |
| 元件的 `views/` | 繪圖清單 ≤ 2 MiB；點陣圖後備 ≤ 8 MiB；清單數 ≤ 672 |
| 預烘天數（F2／F3） | 7 |
| 烘焙切片 | ≤ 20 000 000 燃料且 ≤ 10 秒 |
| 點陣圖後備 | 每天 ≤ 8 個項目；每份清單的光柵成本 ≤ 16 000 000 像素 |
| 一套佈景 | 每種宿主 ≤ 4 個元件，共 ≤ 16 個 |
| 畫布光柵 | ≤ 384 × 192 px，雙緩衝約 0.6 MiB |
| 畫布每格輸入事件 | ≤ 8 |
| 畫布進入前的記憶體餘裕 | 計畫用量 + 12 MiB |
| `deco.lock` 項目數 | ≤ 24；預設 `refresh` 60 分鐘 |
| `deco.icon` 的 `glyph` | ≤ 32 個值；輸出 PNG ≤ 1 MB |
| 動態島 `expanded`／`lock` 高度 | 120 pt |
| 動態島 payload | < 1 KB（測試門檻） |
| 動態島同時工作階段 | 1 |
| 動態島結束後停留 | 15 分鐘 |
| Android 小工具點陣圖 | ≤ 3 × 螢幕寬 × 高位元組 |
| 桌布行程的 VM | ≤ 3 |
| 桌布／桌寵預設頻率 | 12；充電 24 |
| 桌寵的點擊事件 | 每秒 ≤ 4 個 |
| 動態島指示燈規則 | 直徑 < 8 pt、飽和度 > 0.5、色相 20°–50° 或 90°–150° |
| 桌布閒置降頻 | 連續可見 30 秒後 |
| 充電動畫長度／冷卻 | 12 秒／60 秒 |
| 寵物帶高度 | 120 dp |
| 海報序列 | ≤ 8 張 |

## 附錄：C6 新增的 `keyboard.theme` 語法（master plan v2.1 §4 C6）

- `draw.linearGrad`／`draw.radialGrad`：色標 `c2..c7`／`c2..c5` 與位置 `t1..t6`／`t1..t4`（最多 8／6 個，缺的位置等分）。
- `draw.ambient(kind, {bind, react, px, py})`：kind 為 `breathe drift pulse spin pendulum piston scroll flicker hue level squash aim`（編號 1–12），bind 為 `none tapCount wpm combo energy idleAge tapPulse lastHit`；kind 7 以上與 bind 5 以上使清單成為 v3。
- `surface { plate: slide | fade }`：換選中的候選字時，底板滑過去（預設）或在原地淡入。
- `surface { deckShaderLayer: underBackdrop | overBackdrop }`、`surface { overlayLayer: abovePopup | belowPopup }`：圖層順序。
- `keycap { override <目標> { fill #A [-> #B] text #C border #D glow #E r N } }`：目標為單一字元、`space return shift delete symbols toggleLang emoji comma period row0..row3`（最多 48 條；open keys 尚未讀）。
- `view keycap { … }`：對版面的每個鍵各跑一次（最多 128 鍵，每鍵 ≤128 ops／10 KiB／96 面積單位，大塊的 512、`draw.push` 最深 6 層），畫在該鍵的 PUSH 群組內；以 `thisKey.x/y/w/h/row/col/role/index/count/dimmed` 讀目前的鍵（與計畫的 `view keycap(k)` 不同：鍵是命名空間，不是參數）。
- `keycap { style: … pressScale X [Y] faceOnly legendGlow pressLegend #C pressGlow #C R shadowDx N shadowDy N shadowColor #C legendOnFace }`：寫了任何一個 KEY_FX 用字，清單即為 v3（按壓粒子改走 `EMITTER`）。
- `keycap { touch: [on <目標>] in MSms out MSms wave MSms latch MSms hold MSms G push X Y swell N% reach D F margin N lean N finger N pulse N% MSms squash N% }`：按鍵的動作。`in` 是下去多久；回來是 `exp(-t/out) * cos(t/wave)`；`latch` 是手指離開後還停多久；`hold` 之後算按住，對鄰鍵的推力變成 `G` 倍；`push`、`swell`、`reach`、`margin` 是鄰鍵被推開、變大、影響多遠；`finger` 大於 0 時推力從手指的位置算，離鍵的兩端至少這麼遠；`pulse` 是按住重複時一鬆一緊。先寫給所有鍵的一行，再用 `on <目標>` 改個別的鍵。有這一行就不再用 `ANIM_KEY`。
- `keycap { legend: under #淺/#深 accent #淺/#深 by X Y X Y sink X Y track A B C size G% U% S% A% base N% N% hint PT R T [#淺/#深] hide <目標> quiet }`：字怎麼印在鍵上。`quiet` 是候選列沒有字可選時，確認鍵的字用一般鍵的顏色。`under` 是字下面錯開的一層；`sink` 是按下時字跟著走多少；`track` 是中日韓詞、拉丁字母組、空白鍵的字距；`size` 依序是字母組、功能鍵、空白鍵、主鍵相對宿主字級的比例；`base` 是基線在鍵中線下多少；`hint` 是角標，不寫顏色就用那顆鍵的字色淡一點；`hide` 的鍵由 `view keycap` 自己畫。
- `keycap { popup: head W H GAP low H GAP size N% base N% N% spell PT STEP PAD #淺/#深 lift 延遲 進 出 from SX% SY% ROOT% }`：按住浮起的框、裡面的字、進退場；形狀由 `view popover` 畫。有 `legend: cells` 時 `W H GAP` 的單位是格。
- `legend: pressed letters|words|<目標> #淺/#深`：按下時字（和角標）淡入的顏色，放開淡回來；`letters` 是所有字母鍵，`words` 是展開的候選詞和上面的分頁。可以寫好幾次，同一顆鍵以後面的為準。`legend: words <粗細> / <粗細>`：字母組、功能鍵、空白鍵、分頁在淺色和深色的粗細。`popup: ink #淺/#深`：浮起的框裡字的顏色，不寫就和鍵上的一樣。
- `legend: pressed letters|words|<目標> #淺/#深`：按下時字（和角標）淡入的顏色，放開淡回來；`letters` 是所有字母鍵，`words` 是展開的候選詞和上面的分頁。可以寫好幾次，同一顆鍵以後面的為準。`legend: words <粗細>/<粗細>`：字母組、功能鍵、空白鍵在淺色和深色的粗細。`legend: tab #淺/#深`：開著的分頁的字色。`popup: ink #淺/#深`：浮起的框裡字的顏色，不寫就和鍵上的一樣。
- `rigs { puppet channels … / puppet states … / puppet shift MS via S shut S / moment 名 狀態 軌道 值 … / clip 名 MS [always|once] 軌道 ms:值 … / on key|pick|delete|words 姿勢 片段 [片段] / on quiet MS 從 到 / on every A B 姿勢 片段 N% 片段 / on settle 片段 次數 }`：分件小圖的骨架。零件用 `draw.follow("part", …)` 綁到軌道。最多 8 條軌道、8 個姿勢、16 個片段、16 條規則。`puppet shift` 一定要寫（MS 最少 1，要跳格就寫 1）；沒寫的骨架 Core 不收，每個狀態的零件會一起畫出來。片段正在播又被叫到時：不寫是播過一段才重來，`always` 是馬上從頭來，`once` 是先播完。`on words` 是候選列從沒有字變成有字的那一下。
- `legend: cells 參數 foot 高:側邊:下沉 … up 毫秒:格 … marks 右 上 #淺/#深 chips #邊/#邊 #面/#面`：Core 排的字全部落在整格上，一個位元一格，換字不淡入。`參數` 是主題宣告的數字參數名，宿主用它說一格是幾點（§3.1b）。`foot` 依鍵帽高度（格）挑第一個符合的：鍵帽側邊幾格、按下沉幾格；`up` 是放開後先沉幾格再回來；`marks` 是角標離右上角幾格；`chips` 是待機列的標點和面板裡的詞後面那塊底；面板比較高、一列只放一個詞時（九宮格的拼音）改成詞與詞之間一條虛線。選中的分類用 `pill` 的字色。不能按的鍵只有字變淡。
- `legend: cut 名稱 上緣 欄數 十六進位點陣`：主題自己的字形，最寬 32 格、最高 24 格、最多 160 個。`名稱` 是鍵上的字、鍵的代號（`shift`、`emoji`、收起鍵盤的 `dismiss` …），或 `~` 加角標。沒有自帶的字用內建的 12 格像素字。
- 兩隻貓：第一隻寫完後加一行 `puppet next`，後面的行就是第二隻的。牠沿用第一隻的軌道、狀態、`shift`、姿勢和片段，同名的 `moment`、`clip` 再寫一次就只改牠自己的；`on` 規則不沿用，要自己寫，所以兩隻眨眼、睡著的時間可以不同。規則一樣時，眨眼也會各自隨機，不會同時。第二隻的零件用 `draw.follow("part", {puppet: 1, …})`。全部不動時鍵盤才停止重畫；只改狀態的片段只在換狀態時畫一次。最多 8 隻（不一定是貓，燈、箭頭也可以）。
- theme view 預算（16f4f2d 起）：2048 ops、256 KiB、燃料 2 000 000、面積 2048 單位（整個 view 的一次鋪滿是 64 單位）、每條路徑 4096 個動詞、每個 view 16 384 個點；呼叫 `draw.field` 時改為 512 KiB／32 768 ops；超出任一項是 `E-BUD-004`，從不畫一部分；`keyboard.theme` 的 view 可寫字串字面量（每檔最多 64 個，過上架安全閘門）。
- `surface { motionBg: img:<64hex> [gif|webp] [scrim N%] [rest N] [fps N] [delta N%] px W H }`：動畫背景，主機串流解碼，Core 不展開成圖集。`px` 是單幀（長邊 ≤ 480，否則列入 undrawn），必須是檔案真正的大小。`fps` 與 `delta` 只是作者宣告，編譯期**不拿來判斷**（非有限值在讀入時就被拒）。主 App 編譯時（`motion-decode`）讀檔：閃爍閘看檔案本身每幀的顯示時間與平均亮度，一秒內超過 3 次閃爍（亮度正反各 ≥ 10% 的一來一回）就擋下（`E-FLK-001`），沒讀到檔案也擋下；`rest` 那一幀被解成一張靜態圖（`ASST` kind 0，PNG 由 `CompiledThm::stills` 交回），減少動態、省電層與敏感欄位時鍵盤畫的是這張圖，主機從不自己挑幀。檔案是陌生人的：≤ 8 MiB、≤ 240 幀、單幀 ≤ 480 px、解碼總量 ≤ 64 MiB，超過就拒絕（`E-MOTION-ASSET`）。靜態快照（MDL1 v2）不含動畫背景。
