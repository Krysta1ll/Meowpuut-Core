# 喵嗚（Mew）語言核心規格 · `@meow 8.0`

狀態：規範，公開版（`@meow 8.0`）。實作在本倉庫的 `meowpuut-script`、`meowpuut-script-wasm`、`mew-sitegen`。`@meow 8.0` 的能力範圍（決定性燃料計帳之 `while`、任意向量路徑與二／三次貝茲 `draw.path`、合成混合模式 `draw.blend`、多行富文字排版與量測 `draw.textBox`／`draw.textMetrics`、本機沙盒內容定址圖片 `asset.image`、實例化粒子與 2D 物理／彈簧輔助、程序化音效合成與 ADSR 包絡 `sfx.synth`、結構化觸覺序列 `haptic.pattern`、決定性計時器 `timer.*`／`on timer`、受 MAC 與 schema 驗證之結構化存檔 `MSB1`、多點觸控手勢與邊緣狀態路由、零感測器指紋之選擇性傾斜向量 `motion.*`、以及 `web.playground` 宿主），同時無條件守住硬性安全不變量（零打字內容存取、敏感／密碼欄位永不執行、腳本零網路／IPC／任意檔案 I/O、嚴格記憶體／燃料／閃爍上限）。所有執行期預算與裝置速度數字在實機量測前標「未驗證」。

> **語言名稱：喵嗚／Mew。** 檔頭維持 `@meow`、副檔名維持 `.meow`、圍欄標籤維持 ```meow。可分享單位稱「喵罐（cart）」。

本文是規範性文件。「必須／不得」是規範；「建議」不是。宿主專屬 API 由姊妹文件定義：繪圖簽名、封閉列舉、資料欄位、各宿主設定檔在 `HOSTS.md`；鍵盤畫布（pad、輸入、聲音、隱私論證）在 `CANVAS.md`。本文只定義**宿主宣告能力與預算的機制**（§8）和所有文件必須共用的名字（附錄 A）。

---

## 0. 一頁摘要

- 喵嗚是 `@meow` 的超集。既有的 2.1–6.0 腳本走**凍結的舊路徑**，輸出的 canonical JSON 逐位元組不變。
- 一種文法，三個**推斷出來**的層級：T0 `data`（宣告區塊）、T1 `pure`（純函式、bake 期運算、著色器、無狀態的 `view`）、T2 `live`（`state` + `on` 事件／計時器 + `view`）。CPU 端開放帶決定性回邊燃料計帳的 `while`（著色器維持靜態有界 `for`）。
- 8.0 的每一層都**沒有遞迴、沒有動態堆積（heap）**。記憶體用量是編譯期算得出的數字；每次進入處理器、烘焙或 `view` 都在明確的燃料上限內決定性結束，每個程式都有一張可以烘成靜態圖的「海報」。
- 鍵盤主題（`keyboard.theme`）最高 T1，與內建皮膚一樣經由 Mew 前端產出通用繪圖清單 `MDL1` 與 `MSL`／`AGSL` 著色器，雙端共用原生 GPU 重播器；鍵盤畫布（`keyboard.canvas`）與 Nyadeco（`deco.*`）、網頁遊樂場（`web.playground`）共用同一套 `MDL1` 與 `MBC1` VM。
- 活的程式（鍵盤畫布、Nyadeco Live 宿主、網頁遊樂場）用安全 Rust 寫的暫存器位元組碼 VM 執行：每個 basic block 與 `while` 回邊扣燃料、狀態交易式回滾、結構化存檔 `MSB1` 經本機 HMAC 與 schema 雙重驗證、能力遮罩由宿主給。
- 腳本**永遠拿不到**使用者打了什麼字。打字相關的訊號只存在於 GPU 著色器的輸入（型別檢查器強制），點擊位置類輸入在最後一次點擊 1000 ms 後由宿主歸零（§8.6 第 5 點）；敏感／密碼欄位永不執行任何腳本；有持久化、觸控或傾斜向量的宿主，一律沒有打字訊號。
- 分享的永遠是**原始碼**。位元組碼只在本機產生、本機驗證，從不匯入匯出。

---

## 1. 目標與非目標

### 1.1 目標

1. **相容**：每一個 `@meow` 2.1–6.0 腳本維持有效，結果不變（§2）。
2. **外部 LLM 寫得出來、修得回來**：語法是 JS／TS／Rust／Swift 家族的交集；錯誤訊息可以整段貼回去當修復提示（§12）。
3. **一種語言，多個宿主**：鍵盤主題、鍵盤畫布、Nyadeco（喵扮）的桌布／小工具／動態島／鎖定畫面／圖示／充電動畫／桌寵、以及官網 `web.playground`，共用文法、型別、標準函式庫、`MDL1` 繪圖清單和診斷（§8）。
4. **能力天花板不侷限使用者想像力，同時死守硬安全邊界**：提供決定性燃料下的 `while`、貝茲路徑 `draw.path`、混合模式 `draw.blend`、多行文字排版與量測、本機內容定址圖片 `asset.image`、粒子與 2D 物理／彈簧輔助、程序化音效包絡 `sfx.synth`、結構化觸覺 `haptic.pattern`、決定性計時器 `timer.*`、結構化存檔 `MSB1`、多點觸控與零指紋傾斜向量 `motion.*`；同時絕對禁止讀寫打字內容、禁止在密碼／敏感欄位運作、禁止腳本發起任何網路／IPC／任意路徑存取（§7、§8、§15）。
5. **著色器和 CPU 端是同一種語言**：著色器就是一個純函式（§10）。
6. **能烘就烘**：不能現場跑程式的宿主（iOS 小工具、Live Activity）拿到的是 app 預先算好的繪圖清單（§8.4）。

### 1.2 非目標

- 不是通用程式語言：沒有閉包、沒有一級函式、沒有動態字串、沒有 map、沒有模組匯入。
- 不承諾 CPU 與 GPU 的結果逐位元相同；著色器只是外觀，不能回寫狀態。
- 不做 JIT、不產生原生碼、VM crate 不用 `unsafe`。
- 不做 app 內的作品目錄或商店。
- 8.0 嚴格不提供（硬安全與靜態記憶體邊界）：遞迴、動態堆積配置、執行期任意字串拼接、網路／IPC／任意檔案與剪貼簿存取、天氣／步數／音樂等外部隱私權限資料、鍵盤主題的 CPU 打字反應層、鍵盤與全螢幕 Live 宿主的自由文字字面量、原始未量化感測器樣本。

---

## 2. 與 `@meow` 的關係

### 2.1 檔頭

```
@meow <major>.<minor> [base current|classic|pixel] [for <host>]
```

- `base` 的意義不變（N 路徑只接受 `current`、`classic`、`pixel`，其餘報 `E-SYN-001`）。`for` 是新的，省略時是 `keyboard.theme`。**正規形式一律明寫 `for <host>`**：`format()` 永遠印出 `@meow <major>.<minor> [base …] for <完整宿主 id>`，即使原始碼省略了 `for` 也會補上預設宿主 `keyboard.theme`；因此 `@meow 8.0`、`@meow 8.0 for theme` 與 `@meow 8.0 for keyboard.theme` 會格式化成同一份文字並得到相同的內容雜湊。
- 今天的解析器**不檢查**版本號，也接受沒有版本的 `@meow`、`@meow base pixel`、`@meow v6.0`（`crates/meowpuut-skin/src/ugc_dsl.rs`）。從 8.0 起版本號會被讀取並用來分流；檔頭行尾允許 `//` 或 `#` 註解，檔頭前的 UTF-8 BOM（`U+FEFF`）視同空白略過。沒有 `@meow` 檔頭的檔案在 N 路徑報 `E-SYN-001`。
- 副檔名 `.meow`，UTF-8。聊天視窗的圍欄標籤是 ` ```meow `（既有的擷取器已經在找含 `@meow` 行的圍欄區塊）。

### 2.2 版本分流（規範）

| 檔頭版本 | 路徑 | 行為 |
| --- | --- | --- |
| 沒有版本，或 `< 7.0` | **L 路徑（凍結）** | 現有的 `parse_meow_script_to_json → normalize_lenient_theme → validate`，一個位元組都不改。新前端也會跑一遍，但只用來產生更好的診斷，**不能否決**舊腳本。 |
| `7.x` | 拒絕（草稿已廢棄） | `E-VER-003`。`@meow 7.0` 草稿從未對外出貨，已廢棄（§2.4）：不解析、不遷移，也**不**退回 L 路徑。診斷訊息要求把腳本改寫成 `@meow 8.0`，可以整段貼回 AI 修復（§12.3）。 |
| `8.x` | **N 路徑（新）** | 本文。 |
| `≥ 9.0`，而且檔案裡沒有任何 8.0 構造（沒有新的頂層項目、沒有 `${`、沒有 `for <host>`） | **L 路徑** | 今天的解析器不看版本號，所以這種檔案今天是被接受的；照舊處理並給 `W-VER-002`。 |
| `≥ 9.0`，其餘情況 | 拒絕 | `E-VER-001`，提示更新 app。 |

### 2.3 相容規則

- **C1 凍結。** L 路徑的輸出必須與變更前逐位元組相同。驗收：黃金語料（所有內建主題、提示模板內的範例、匯出的主題、模糊變異）的 canonical JSON 前後 `diff` 為零。
- **C2 超集。** 一個合法的 6.0 腳本只把檔頭改成 `8.0`，就是合法的 T0 程式，產生相同的 JSON。實作方式見 C7，這讓 C2 幾乎自動成立。三個配合條件：(a) 沒有任何程式層項目的檔案（T0）沿用舊路徑的 64 KiB 上限，不受 32 KiB 限制（§3.4）；(b) 舊著色器內文不計入 token 上限；(c) 結尾聊天文字的處理與舊解析器相同（C8）。**L1 階段的例外**：含舊 C 風格著色器內文的 6.0 主題在 L1 換成 `8.0` 檔頭會得到 `E-SHD-008`（因舊 C 風格前端屬於 L2 範疇，見 C4、§10.6）；原 `6.x` 檔頭維持走凍結的 L 路徑不變。另註：舊測試中名為「7.0 flappy」的樣本實際檔頭為 `@meow 6.0 base pixel` 並含已廢棄的 `stage` 區塊，維持 `6.0` 時走 L 路徑，換成 `8.0` 則依 §2.4 報 `E-SYN-004`（不屬合法 6.0 主題）。
- **C3 新項目不佔舊名字。** 新的頂層項目名（`cart kit params struct let fn state save sprite on view`）不得等於任何舊區塊名、別名或正規化同義詞。已對照別名表（`crates/meowpuut-skin/src/ugc_dsl.rs`；已廢棄的 7.0 草稿另有 `stage|arcade|game|playground`，§2.4）確認目前沒有衝突。`shader` 是 `deckShader` 的別名、`type` 是字型區塊、`keys` 是 `keycap` 的別名，所以本文不用這三個字當項目名。CI 必須有一條測試檢查這件事。
- **C4 舊著色器。** C 風格的 `float4 meowShader(...) { ... }` 內文在 L2 舊 C 前端落地後仍合法：新前端先嘗試把它解析成同一棵 AST（§10.6）。解析失敗時（**含 L1 尚未提供舊 C 前端的情況**）：
  - **L 路徑（檔頭 < 7.0，或沒有版本）與本機已經安裝的舊主題**：退回今天的原文貼入路徑，給警告 `W-SHD-001`（L 路徑本身維持原封不動）。
  - **N 路徑（8.x 檔頭）**：`E-SHD-008`，拒絕。8.0 檔頭的分享碼不能靠「故意寫出解析不了的 C 內文」躲開常數迴圈上界、呼叫圖、函式白名單與污染檢查；在 L1 階段，出貨中的 6.0 含 C 著色器範本改寫成 `8.0` 檔頭亦依此規則報 `E-SHD-008`，該樣本的換檔頭相容驗收排在 L2（§18 測試 2、§19）。
  - **C4a（對凍結路徑的一項安全修補，不屬於語言）**：今天的驗證器只數 `for` 的個數（≤ 2），不看迴圈上界（`crates/meowpuut-skin/src/ugc_schema.rs`），所以 `for (int i = 0; i < 100000; i++)` 兩層巢狀是合法的 6.0 著色器。從 L2 起，**新匯入**（貼上、`MPT2-`、外來的 `.mptheme`）的舊著色器要多過一條 token 層檢查：每個 `for` 的上界必須是 ≤ 64 的整數字面量，否則 `E-SHD-009`。已安裝的主題不重新檢查。這會拒絕今天能匯入的極少數腳本，是 C1 唯一的例外；黃金語料裡是否有超過 64 的樣本：未驗證。
  兩條著色器路徑會長期並存，這是已知成本。
- **C5 降級匯出。** 沒有用到任何 8.0 構造的程式，匯出時印成 `@meow 6.0`，分享碼仍是 `MPT2-`，舊版 app 可以照常匯入。
- **C6 schema 不動。** 鍵盤主題烘出來的仍是 `theme.json` schema 2（`THEME_SCHEMA = 2`，`crates/meowpuut-skin/src/ugc_schema.rs`）。
- **C7 插槽靠「先展開成舊文字」實作。** N 路徑裡的宣告區塊不另寫解析器：前置處理（`expand`）先把 `${…}` 插槽和產生器求值、印成字面的舊語法文字，再把整份文字交給**原封不動**的舊解析器。舊的逐行解析器直接吐 JSON、沒有 AST，這個做法讓它們完全不用改。`expand` 怎麼印數字、怎麼避開舊解析器的百分比猜測，規定在 §3.1。
- **C8 結尾聊天文字照舊行為。** 舊解析器在已經讀到至少一個區塊之後，遇到第一個「頂層、不含 `{`」的行就停止，後面的內容（包括後面的區塊）全部丟掉（`crates/meowpuut-skin/src/ugc_dsl.rs`）。N 路徑用同一條規則（§4 補充規則 6），所以區塊之間夾了一句聊天的 6.0 腳本，換成 8.0 檔頭後得到相同的 JSON；另外多給一則 `W-SYN-008`，說明有幾個區塊被丟掉。

### 2.4 7.0 草稿廢棄

背景：曾有一份沒有任何客戶端執行的 `@meow 7.0` 草稿（`deckMode`、`effects.stage`、`effects.canvas`）。本文第 1、2 版因此假設外面可能有 7.0 腳本，規劃了一條遷移路徑（`migrate7` 模組）把它們改寫成 8.0。

**`@meow 7.0` 草稿從未對外出貨，直接廢棄，不遷移。**

為什麼廢棄而不遷移：

1. 沒有對外出貨，就沒有需要被遷移的使用者腳本；遷移路徑沒有受益者。
2. 遷移本來就不是無損的：會打字的畫布區域必須丟棄（隱私規則，腳本不得輸出文字），三鍵、八鍵、4×3 三種版面在 8.0 沒有對應物。
3. 省下的東西：`migrate7` 模組、六個遷移診斷、一項一致性測試，以及「主幹必須長期保留一份從未被任何客戶端執行過的文法」這件事。

廢棄之後的行為與工作：

- 檔頭是 `7.x` 的腳本得到 `E-VER-003`（§2.2），不解析內容。訊息的格式照 §12.1，`fix` 行要讓使用者或 AI 知道該怎麼做：

```
E-VER-003  line 1, col 7: `@meow 7.0` was an unreleased draft and is not supported
    1 | @meow 7.0
      |       ^^^
  expected: `@meow 8.0` (or a 2.1-6.0 header for a plain theme)
  fix: rewrite this script as `@meow 8.0`; replace `deckMode`, `effects.stage` and `effects.canvas` with a `for keyboard.canvas` program (`cart`, `state`, `on`, `view`).
```

- 本文不再有的東西：`7.x` 的遷移路徑（第 2 版稱為 M 路徑）、`migrate7` 模組、診斷 `N-MIG-701`、`N-MIG-702`、`W-MIG-703`、`N-MIG-704`、`W-MIG-705`、`N-MIG-706`、測試 16。這六個代碼從未發布；編號保留，不挪作他用。

7.0 草稿裡仍有價值、8.0 已經吸收的部分照舊保留。它們是**取材自已廢棄的 7.0 草稿**的 8.0 內容，不是遷移的結果：

| 7.0 草稿裡的東西 | 8.0 的對應 | 規範位置 |
| --- | --- | --- |
| `effects.stage` 的罐頭玩法 | 不是語言構造。其中用得到 `one`／`two` 版面的幾個，取材改寫成隨 app 附帶、用喵嗚寫的程式（原創命名） | `CANVAS.md` §19 Q-14 |
| `stage` 的規則字串（`init/tick/act/left/right/hit/goal`） | 一般的 `state` 與 `on start`／`on tick`／`on press` 處理器 | §6、`CANVAS.md` §7 |
| `effects.canvas` 的繪圖指令 | `view` 裡的 `draw.*` 呼叫 | `HOSTS.md` §3、`CANVAS.md` §8 |
| 單鍵、雙鍵的 pad 版面 | `cart.pads: one`／`two`（另有 `none`、`keys`）。三鍵、八鍵、4×3 沒有對應的版面 | `CANVAS.md` §6.2 |
| 舞台音效的五個配方（`playStageSfx`） | `sfx.play` 沿用這五個配方，全部換成中性的名字 | `CANVAS.md` §9.1、§9.2 |
| 畫布區域的 `key` 欄位（會打字） | **沒有對應，也不會有**：腳本不得輸出文字 | §8.6 |

殘餘風險：如果日後發現確實有含 7.0 模板的版本流出，拿到 7.0 腳本的使用者會看到 `E-VER-003`，照 `fix` 行請 AI 改寫即可；屆時是否補做遷移，另開決策。

---

## 3. 詞法

一個檔案有三個詞法層，由所在的項目決定：宣告層（§3.1）、程式層（§3.2）、sprite 層（§3.2a）。頂層（項目之間）用宣告層的註解規則：整行的 `//` 或 `#` 開頭都是註解。

### 3.1 宣告層（不變）

用在所有舊區塊，以及 `cart { }`、`kit { }` 的內容。逐行讀取；`#` 與 `//` 註解、十六進位顏色、`#亮 / #暗` 顏色對、單位後綴與 `(2,150] ÷ 100` 的百分比猜測（`crates/meowpuut-skin/src/ugc_dsl.rs`）全部照舊。

`cart`／`kit` 區塊裡，`//` 註解可以出現在行尾。區塊標頭的不透明度（`BLOCKHEAD @ PCT`）必須是 `0` 到 `100`（含兩端）的有限百分比，缺少數值、超出範圍或未帶 `%` 都是 `E-SYN-001`；區塊標頭不得放插槽（`E-SLT-001`）。在 8.x 的 N 路徑，區塊結束 `}` 同一行後面再出現程式碼維持報錯（`E-SYN-001`；多餘的 `}` 是 `E-SYN-003`；舊 6.x 檔頭走凍結的 L 路徑不受影響），而緊接在 `{` 之後以 `//` 或非色碼 `#` 開頭的內文片段也是 `E-SYN-001`。

唯一的新東西是**插槽** `${ expr }`：行分割器把同一行內成對的 `${ … }` 視為一個 token（插槽不得跨行，未閉合報 `E-SYN-003`），交給程式層的運算式解析器。單位寫在大括號**外面**，例如 `${20 + 3 * k}%`、`${tilt}deg`；把單位寫在大括號裡面（例如 `${45deg}`、`${x * 1%}`）不會自動修補，而是報 `E-SLT-004` 並在 `fix` 行給出確切改寫（如 `${45}deg`）。插槽外可接的單位後綴為 `%`、`x`、`pt`、`px`、`deg`、`rad`、`ms`、`s`，實際接受哪一個由下方位置表決定。

**`expand` 怎麼把插槽印成舊文字（規範）：**

1. `expand` 帶一張**位置表**，逐一標出舊解析器每個數字或顏色位置用的是哪一種讀法：`pct_or_unit`（`parse_pct_or_unit`，`crates/meowpuut-skin/src/ugc_dsl.rs`）、`deg`、`int`、`plain`（對應舊讀法剝除的單位如 `x`、`pt`、`rad`）、顏色（`Color`）、顏色對（`ColorPair`）。L1 已從 Core 的 `ugc_dsl.rs` 建立並驗證 **106 個插槽位置**（涵蓋 `palette`／`palette light`／`palette dark` 的 `deck`/`bar`/`pill`/`keys`、`surface` 的 `material`/`shader`/`circadian`、`keycap` 的 `style`/`sculpt`/`artisan`/`override`，以及 `motifs`／`layers`／`rigs` 的關鍵字引數、尾端顏色與 `@` 不透明度；見 `tests/s4_legacy.rs`）。尚未建表的位置（`effects`、`layout`、`type` 及 `surface { shader: … }` 的裸強度）一律保守報 `E-SLT-001`。
2. `pct_or_unit` 位置的舊讀法會把**任何**不帶 `%` 的數字（包括帶 `x`、`pt` 的）在 `(2, 150]` 之間時除以 100。所以這類位置的插槽**必須**寫 `%` 或 `x`，少了（或寫錯單位，或把單位寫在大括號內）是 `E-SLT-004`；`expand` 一律印成帶 `%` 的文字：`${v}%` 印成 `v%`；`${v}x` 印成 `(v × 100)%`。這樣 `${3}x` 得到 3.0，不會被猜成 0.03。
3. 其他位置：插槽的單位必須是該位置的舊文法要求的那一個（或都不寫；寫成別的單位或對顏色／整數位置加單位都是 `E-SLT-004`），值照舊欄位預期印出（例如 `deg` 位置印成度數）。**整數位置（`int`，如 `count`、`seed`）收到非整數值時報 `E-SLT-003`**（`fix` 行提示使用 `round`／`floor`／`ceil`，絕不原樣印出小數、也不靜默取整）。
4. 數字一律以二進位浮點值在第六位有效數字做四捨六入五成雙（round half to even）後印成最短十進位（不用指數記法），去掉多餘的 0；`-0` 印成 `0`。
5. 顏色印成 `#RRGGBB` 或 `#RRGGBBAA`。在 `BakeTheme` 烘焙期，`scheme(a, b)` 經過純色函式（如 `shade`、`mix`、`alpha`）後維持成對顏色（逐邊套用）；顏色對只能填進舊文法寫 `#亮 / #暗` 的位置，印成 `#A / #B`，在單色位置（含頂層 `let` 中取通道、`contrast`、`vec4(c)`、`==` 或單色插槽）使用顏色對都是 `E-SLT-003`。

### 3.2 程式層（新）

用在 `params state save struct let fn on view` 的內容、插槽內部，以及產生器的標頭。

| 項目 | 規則 |
| --- | --- |
| 空白 | 不具意義。縮排沒有語意。 |
| 註解 | 只有 `//` 到行尾。**`#` 在程式層永遠是顏色字面量的開頭**，不是註解。 |
| 識別字 | `[A-Za-z_][A-Za-z0-9_]*`，最長 32 字元（超過報 `E-LIM-004`）。慣例是 camelCase（配合既有的 `deckShader`、`keyText`）。 |
| 雙向控制字元 | **全檔禁用（Trojan Source 防護）**：擷取後的 N 路徑原始碼任何位置（包含註解與字串內）出現雙向控制字元 `U+202A`–`U+202E`、`U+2066`–`U+2069`、`U+200E`、`U+200F`、`U+061C`，一律報 `E-LEX-001`。 |
| 數字 | `12`、`0.5`、`.5`、`1e3`。只有一種數字型別。 |
| 單位後綴 | **緊貼**數字、中間不得有空白，且只能是這五個：`deg`（→ 弧度）、`ms`（→ 秒）、`s`（秒）、`min`（→ 秒）、`pt`（不換算）。其他字母緊貼數字是 `E-LEX-003`。先吃指數（`1e3`）再看後綴。 |
| `%` | 在程式層是取餘數運算子。程式層沒有百分比字面量（寫 `0.4`）。**唯一的例外**：數字字面量**緊貼**著 `%`（中間沒有空白），而且 `%` 後面是換行、檔尾或 `)` `,` `]` `}` `;` 之一時，這個 `%` 不是運算子，正規化器把 `40%` 改寫成 `0.4` 並給 `N-NRM-011`；這種 `%` 不會讓敘述接續到下一行。 |
| `x` 後綴 | 程式層不存在（只在宣告層）。 |
| 顏色 | `#RGB`、`#RGBA`、`#RRGGBB`、`#RRGGBBAA`。`#` 後面不是 3／4／6／8 個十六進位數字是 `E-LEX-004`。 |
| 顏色對 | 程式層**沒有** `#L / #D` 字面量；寫 `scheme(#L, #D)`。「顏色 ÷ 顏色」是型別錯誤 `E-TYP-009`，fix 行提示改用 `scheme`。 |
| 字串 | 雙引號，不支援跳脫，最長 24 個 Unicode 純量。只當列舉符號和文字字面量用。彎引號 `“ ”` 當定界符時正規化成 `"`（`N-NRM-023`）。 |
| 敘述結束 | 換行或 `;`。括號深度為 0、且上一個 token 不是二元運算子／`,`／`.`／`?`／`:` 時，換行結束敘述（上一列說的「緊貼數字的 `%`」不算二元運算子）；下一行若以 `.`、`?`、`:`、`&&`、`\|\|`、`+`、`*`、`/`、`%` 或比較運算子開頭，視為接續。同一行上連續兩個敘述中間沒有分隔（`{ a = 1  b = 2 }`）**可以解析**：當下一個 token 無法延續目前的運算式時，就開始新敘述，並給 `N-NRM-012`；格式化器會拆成兩行。 |

### 3.2a sprite 層

只用在 `sprite` 項目（§9.4）。它讓 `7x5`、`.11..1.` 這類寫法不必經過程式層的數字詞法（在那裡 `7x5` 是「數字緊貼未知單位」，`.11..1.` 會被切成 `.11`、`..`、`1.`）。

| 位置 | 規則 |
| --- | --- |
| `sprite` 後面 | 一個識別字，然後一個 `SIZE` token：`[0-9]+x[0-9]+`，中間沒有空白（`7x5`） |
| `[ … ]` 調色盤 | 回到程式層（裡面是運算式） |
| `{ … }` 本體 | 逐行讀取。每個非空行去掉前後空白後必須是一個 `PIXELROW`：`[.1-7]+`。行內不得有空白或其他字元；整行的 `//` 註解可以出現。遇到單獨一行的 `}` 結束 |

### 3.3 保留字

```
let var fn on view state save params kit cart struct sprite use
for in while if else return break continue true false
loop match import                    // 保留，8.0 不可用
num bool str text color vec2 vec3 vec4 image list
```

下列名字是內建或宿主的命名空間與函式，也不能當使用者識別字（`E-NAM-005`），不論目前的宿主有沒有授予它們：

```
time timer rand kit device box L draw path asset particles motion a11y pad touch sfx haptic clock date battery session
```

外加 §11 的所有標準函式名。唯一例外見 §10.2（著色器進入函式的參數可以叫 `time`）。`body` 不在這張表：它只在授予 `body` 能力的宿主（`pet.pattern`）裡是命名空間，其他宿主的程式可以拿它當自己的名字（例如衣服部位 `wear body`）。能力名與命名空間名一律相同（觸覺的能力是 `haptic`，不是複數；寫成 `haptics` 會被正規化，`N-NRM-022`）。

### 3.4 解析期上限

| 項目 | 上限 | 依據 |
| --- | --- | --- |
| 原始碼 | 含程式層項目的檔案：32 KiB。沒有任何程式層項目的檔案（T0，包括只換檔頭的舊腳本）：64 KiB，與舊路徑相同（`limits::MANIFEST`，`crates/meowpuut-skin/src/lib.rs`） | 32 KiB 讓 `MPT3-` 分享碼裝得下（§14）；64 KiB 是為了 C2 |
| 程式層 token 數 | 6000，所有宿主相同。舊的 C 風格著色器內文不計入 | 32 KiB 的原始碼以平均 5 位元組一個 token 估算約 6500 個（未驗證），所以這條和大小上限是同一個量級；用 token 計是為了不怕空白和註解灌水。早先的草案給鍵盤宿主 3000，沒有站得住的理由，已取消 |
| 區塊巢狀深度 | 16 | 在遞迴下降之前檢查，超過報 `E-LIM-003`，保護解析器的原生堆疊 |
| 運算式深度 | 32 | 同上（同時計樹深度與遞迴深度，超過報 `E-LIM-003`） |
| 烘焙期求值合併深度（`EVAL_DEPTH`） | 160 | 自頂層 `let`、插槽或產生器標頭起算，把運算式、區塊與使用者函式呼叫合併計數；超過報 `E-LIM-003`。所有遞迴走訪皆帶明確深度預算，使整條前端管線在 Release 建置下可安全跑在 256 KiB 執行緒堆疊內，永不因堆疊溢位中止 |
| AST 節點 | 20 000 | 超過報 `E-LIM-004`；編譯器本身也在處理不可信輸入 |
| 型別巢狀深度 | 4（`[[T; N]; M]` 是 2） | 超過是 `E-LIM-005` |
| 單一值的攤平大小 | 1024 格 | 用飽和的 `u32` 乘法在**具現化任何值之前**算出；超過是 `E-LIM-005`。這擋住 `[[[[num;256];256];256];256]` 和用 `let b = [a, a, a, a]` 逐層放大的寫法 |
| `check`／`fold` 的工作記憶體 | 1 MiB | 超過就停並回報 `E-LIM-005`；折疊期的值全部受上一列限制，所以正常程式碰不到 |
| 一次回報的診斷與正規化紀錄 | 診斷 10 則；`N-NRM` 紀錄另計 32 則 | 10 則上限套用於錯誤與警告合計（若警告已填滿上限，後續錯誤可頂替警告以保留失敗原因）；`N-NRM` 正規化紀錄分開存放、上限 32 則，避免拼寫修補蓋掉真正錯誤。超過上限而被省略的獨立訊息數記於 `Report::dropped`（重複訊息與大括號不平衡後的連鎖抑制不計入） |

---

## 4. 文法（EBNF）

大寫是詞法單位。`NEWLINE` 只在宣告層有意義。

```ebnf
file        = [ BANNER ] header { item } [ TRAILING_CHAT ] ;
header      = "@meow" [ VERSION ] [ "base" IDENT ] [ "for" host ] NEWLINE ;
host        = IDENT { "." IDENT } ;

item        = declBlock | cartBlock | kitBlock
            | paramsBlock | structDecl | letDecl | fnDecl
            | stateBlock | saveBlock | spriteDecl
            | handler | viewDecl ;

(* ---------- 宣告層 ---------- *)
declBlock   = BLOCKHEAD [ "@" PCT ] "{" declBody "}" ;
declBody    = { declLine | genLine | useLine }
            | LEGACY_SHADER_BODY ;                      (* 只在 deckShader / capShader *)
declLine    = LEGACY_LINE ;        (* 2.1–6.0 的逐行文法；任何數字或顏色 token 可以換成 slot *)
slot        = "${" expr "}" [ UNIT ] ;
genLine     = "for" IDENT "in" expr ".." expr "{" { declLine | genLine } "}"
            | "if" expr "{" { declLine | genLine } "}" ;
useLine     = "use" IDENT ;        (* 只在 deckShader / capShader 區塊內 *)

cartBlock   = "cart" "{" { SEP } [ entry { SEP { SEP } entry } ] { SEP } "}" ;
kitBlock    = "kit"  "{" { SEP } [ entry { SEP { SEP } entry } ] { SEP } "}" ;
entry       = IDENT ":" WORDS ;    (* WORDS 讀到 SEP 或區塊的 "}" 為止 *)
SEP         = NEWLINE | ";" ;

(* ---------- 程式層 ---------- *)
paramsBlock = "params" "{" { paramDecl } "}" ;
paramDecl   = IDENT ":" type "=" literal [ "in" literal ".." literal [ "step" literal ] ] ;
structDecl  = "struct" IDENT "{" fieldType { "," fieldType } [ "," ] "}" ;
fieldType   = IDENT ":" type ;
letDecl     = "let" IDENT [ ":" type ] "=" expr ;
fnDecl      = "fn" IDENT "(" [ param { "," param } ] ")" [ "->" type ] block ;
param       = IDENT [ ":" type ] ;                      (* 省略型別時是 num *)
stateBlock  = "state" "{" { field } "}" ;
saveBlock   = "save"  "{" { IDENT ":" saveType "=" expr } "}" ;
saveType    = "num" | "bool" | "vec2" | "vec3" | "vec4" | "color"
            | STRING { "|" STRING }
            | "[" saveType ";" INT "]"
            | IDENT
            | "{" IDENT ":" saveType { "," IDENT ":" saveType } "}" ;
field       = IDENT ":" type [ "=" expr ] ;
spriteDecl  = "sprite" IDENT SIZE "[" expr { "," expr } "]" "{" { PIXELROW } "}" ;   (* sprite 層，§3.2a *)
handler     = "on" IDENT [ "(" [ IDENT ] ")" ] block ;
viewDecl    = "view" [ IDENT ] block ;

type        = "num" | "bool" | "str" | "text" | "color" | "vec2" | "vec3" | "vec4" | "image"
            | IDENT                                     (* struct 名 *)
            | STRING { "|" STRING }                     (* 封閉列舉 *)
            | "[" type ";" INT "]"                      (* 定長陣列 *)
            | "list" "<" type "," INT ">"               (* 定容清單 *)
            | "{" fieldType { "," fieldType } "}" ;     (* 匿名記錄 *)

block       = "{" { stmt [ ";" ] } "}" ;
stmt        = "let" IDENT [ ":" type ] "=" expr
            | "var" IDENT [ ":" type ] "=" expr
            | place assignOp expr
            | ifStmt
            | "for" IDENT "in" expr [ ".." expr ] block
            | "while" expr block
            | "draw" "." "path" "(" [ args ] ")" block
            | "return" [ expr ]
            | "break" | "continue"
            | postfix ;                                 (* 必須以呼叫結尾 *)
ifStmt      = "if" expr block { "else" "if" expr block } [ "else" block ] ;
assignOp    = "=" | "+=" | "-=" | "*=" | "/=" ;
place       = name { "." IDENT | "[" expr "]" } ;
name        = IDENT | "state" | "save" | "kit" ;

expr        = ternary ;
ternary     = or [ "?" expr ":" expr ] ;
or          = and { "||" and } ;
and         = cmp { "&&" cmp } ;
cmp         = add [ ( "==" | "!=" | "<" | "<=" | ">" | ">=" ) add ] ;
add         = mul { ( "+" | "-" ) mul } ;
mul         = unary { ( "*" | "/" | "%" ) unary } ;
unary       = [ "-" | "!" ] postfix ;
postfix     = primary { "." IDENT | "[" expr "]" | "(" [ args ] ")" } ;
args        = expr { "," expr } [ "," ] ;
primary     = NUMBER | COLOR | STRING | "true" | "false" | name
            | ( "vec2" | "vec3" | "vec4" ) "(" args ")"
            | "(" expr ")"
            | "[" [ args ] "]"
            | "{" IDENT ":" expr { "," IDENT ":" expr } [ "," ] "}" ;
literal     = [ "-" ] NUMBER | COLOR | STRING | "true" | "false" ;
```

詞法單位的定義（EBNF 以外的部分）：

| 單位 | 定義 |
| --- | --- |
| `VERSION` | `[v]數字[.數字]`，例如 `8.0`、`6`、`v6.0`。可省略（省略時走 L 路徑，§2.2） |
| `BLOCKHEAD` | 一到兩個字，不分大小寫、中間的空白折成一個，查舊解析器的別名表（`crates/meowpuut-skin/src/ugc_dsl.rs`）：`surface`；`palette light`／`light palette`；`palette dark`／`dark palette`；`palette`；`keycap`／`keycaps`／`keys`；`layers`／`layer`；`motifs`／`motif`；`deckShader`／`deck shader`／`shader`；`capShader`／`cap shader`／`keycapShader`／`keyShader`；`rigs`／`rig`；`effects`／`effect`；`layout`；`type`／`typography`／`font`。以主幹的表為準（7.0 草稿的名字不在其中，§2.3 C3、§2.4） |
| `LEGACY_LINE` | 舊文法的一行。行內可以有成對的 `{ … }` 子區塊（`artisan space { … }`、`override return { … }`，`crates/meowpuut-skin/src/ugc_dsl.rs`）；`expand` 只看 `${ }`，其餘原樣交給舊解析器 |
| `LEGACY_SHADER_BODY` | `deckShader`／`capShader` 區塊裡，從 `{` 到與它配對的 `}` 之間的原文，內容含 `float4 meowShader(` 或 `float4 meowCapShader(`。裡面的大括號與 `;` 屬於 C 文法（§10.6），不屬於本 EBNF |
| `SIZE`、`PIXELROW` | §3.2a |
| `BANNER`、`TRAILING_CHAT` | 檔頭之前、以及腳本結束之後的任何文字（補充規則 6） |

補充規則（EBNF 表達不了的）：

1. `if`、`for`、`while` 的標頭運算式裡，記錄字面量 `{ … }` 必須加括號（和 Rust 相同，否則報 `E-SYN-005`），避免和區塊的 `{` 混淆。`draw.path(c, opts?) { … }` 的區塊內只允許控制流程、純區域運算與 `path.*` 動詞（呼叫其他 `draw.*` 或巢狀 `draw.path` 為 `E-EFF-008`）。
2. 敘述位置的 `postfix` 必須是呼叫；`a + b` 單獨一行是 `E-SYN-006`。
3. 比較運算子不串接：`a < b < c` 是 `E-SYN-007`。
4. `SIZE` 是 `寬x高`，中間沒有空白（`7x5`）。`PIXELROW` 是一列 `.` 與 `1`–`7`，長度等於寬，列數等於高（否則 `E-SPR-001`）。
5. `genLine` 只允許出現在 `layers`、`motifs`、`rigs` 三種清單區塊（否則 `E-GEN-001`）。產生器的 `if` **沒有 `else` 分支**；在任何宣告區塊的產生器 `if` 後寫 `else` 都是 `E-SYN-001`。
6. **腳本在哪裡結束（與舊解析器相同，C8）。** 在大括號深度 0 的位置，一行算是「項目的開頭」，若且唯若它是下列之一：
   - 含 `{`，而且 `{` 前面是一個 `BLOCKHEAD`（可帶 `@ N%`，其中 `N` 必須是 0–100 含兩端的有限百分比，見 §3.1），或是 `cart`、`kit`、`params`、`state`、`save`、`struct 名字`、`fn 名字(…)`、`on 名字`、`view [名字]`、`sprite 名字 SIZE […]` 其中一種形狀；
   - 以 `let 名字` 開頭，後面接 `=` 或 `: 型別 =`。

   在 N 路徑，宣告區塊結束 `}` 同一行後面再出現程式碼為 `E-SYN-001`。已經讀到至少一個項目之後，第一個不是空行、不是註解、也不是項目開頭的頂層行，就是 `TRAILING_CHAT` 的開始：從這一行起全部忽略（包括後面看起來像區塊的東西），並給 `W-SYN-008`。所以 `let me know if…`、`on iOS this…`、`view this as…`、`for best results…` 這類以關鍵字開頭的聊天句子不會被當成項目。讀到第一個項目之前的非項目行一律略過。含 `{` 但名字不認得的頂層行仍然是錯誤 `E-SYN-004`（舊解析器的 `parse_block_head` 也是報錯，`crates/meowpuut-skin/src/ugc_dsl.rs`）。
7. **欄位名位置接受保留字**：`.` 之後的名字，以及記錄字面量和選項記錄的鍵（`{size: 18, color: kit.ink}`），可以是保留字。函式呼叫採用位置引數（後接可選的選項記錄字面量，見 §11.6），沒有具名引數語法；在引數邊界寫成 `name: expr` 會報錯並附上正確簽名與位置引數改寫建議。
8. 數字詞法：`..` 優先於小數點，所以 `0..1` 是「0、`..`、1」，不是 `0.` 和 `.1`。
9. 本節範例之所以把頂層常數叫 `tint` 而不是 `accent`，是因為著色器函式有一個叫 `accent` 的參數，而遮蔽是錯誤（`E-NAM-003`）。
10. 項目的先後順序不影響意義（格式化器會重排，§13）；名字可以先用後宣告。`params` 的 `in lo..hi [step s]` 範圍語法僅適用於 `num` 型別（`color` 僅有預設值，沒有範圍語法），且必須滿足 `lo < hi` 與 `0 < s <= hi - lo`（見 §6.1）。

### 4.1 範例 A：T0，只換檔頭的舊腳本

```meow
@meow 8.0

surface {
  material: enamel 72%
  glass: cloud soft
}

palette light {
  deck: #DCE8E6 -> #C8DAD7 @ 180deg
  bar: #E7F0EE ink #1F3332 / #556E6C
  pill: #3E6B68 -> #2E5250 text #F7FBFA
  keys: #EAF2F0 util #D4E2DF text #1C2F2E border #A9C1BE accent #3E6B68
}

layout { }
type { }
```

推斷層級 T0。匯出時會印回 `@meow 6.0`（C5）。

### 4.2 範例 B：T1 鍵盤主題（參數、常數、插槽、產生器、著色器）

```meow
@meow 8.0 for keyboard.theme

params {
  hue: num = 0.50 in 0..1
  peaks: num = 4 in 2..6 step 1
}

let paper = hsl(hue, 0.28, 0.92)
let ink = hsl(hue, 0.30, 0.15)
let tint = scheme(hsl(hue, 0.38, 0.32), hsl(hue, 0.36, 0.58))

palette light {
  deck: ${paper} -> ${shade(paper, -0.06)} @ 180deg
  bar: ${shade(paper, 0.03)} ink ${ink} / ${mix(ink, paper, 0.35)}
  pill: #3E6B68 -> #2E5250 text ${paper}
  keys: ${shade(paper, 0.04)} util ${shade(paper, -0.08)} text ${ink} border ${mix(ink, paper, 0.7)} accent #3E6B68
}

motifs {
  for i in 0..peaks {
    mountainRange at ${(i + 0.5) / peaks * 100}% 82% scale ${0.9 + 0.25 * (i % 2)}x rot 0deg ${tint} @ 24%
  }
  if peaks <= 4 {
    moonPhase at 84% 20% scale 0.75x rot -12deg #C9A96E / #DFC189 @ 32%
  }
}

fn mist(uv: vec2, time: num, accent: vec3) -> vec4 {
  var v = 0.0
  for i in 0..3 {
    let k = 1.7 + i * 1.3
    v += sin(uv.x * k + time * 0.3 + cos(uv.y * k * 0.8)) / k
  }
  return vec4(mix(accent, vec3(1.0), 0.2 + 0.2 * v), 0.4)
}

deckShader @ 38% { use mist }

layout { }
type { }
```

整個檔案在主 app 裡烘成 schema 2 的 `theme.json`：`peaks = 4` 時 motif 共 5 個（≤ `MAX_MOTIFS` = 8，`crates/meowpuut-skin/src/ugc_schema.rs`）；`mist` 由發射器印成舊方言著色器文字（§10.4）。鍵盤擴充套件看到的東西和今天完全一樣。

這個範例只有 `palette light`，沒有 `palette dark`、`keycap`、`effects`：舊解析器只要求至少一個調色盤區塊，其餘都有預設值，所以它是合法的。頂層 `let` 依賴 `params`（`hue`）是允許的（§6.1）。`mix(accent, vec3(1.0), 純量)` 用的是 §11.1 的混合多載。

### 4.3 範例 C：T1 的 `view`（Nyadeco 小工具，烘成時間軸）

```meow
@meow 8.0 for deco.widget

cart {
  needs: battery draw kit
  sizes: small
  refresh: 15min
}

kit {
  deck: #F6F1E7 / #1B1F24
  ink: #2B2A28 / #ECE7DC
  accent: #D98E5F / #F0A878
}

view small {
  draw.rrect(0, 0, box.w, box.h, kit.radius, kit.deck)
  for i in 0..5 {
    let lit = battery.level > i * 0.2 + 0.05
    draw.circle(18 + i * 11, 18, 3.5, lit ? kit.accent : alpha(kit.ink, 0.3))
  }
  draw.clock(14, box.h - 18, {size: 24, color: kit.ink})
  a11y(L.battery, {value: round(battery.level * 100)})
}
```

`draw.*`、`box.*`、`battery.*`、`L.*` 的簽名在 `HOSTS.md` §3。現在時間用 `draw.clock`（系統自我更新的元件，對應 `MDL1` 的 `LIVE_CLOCK`），**不要**用 `fmt("{:02}:{:02}", clock.hour, clock.minute)`：烘焙宿主在兩個時間軸項目之間不會重算，那樣寫分鐘最多會錯 14 分鐘（`HOSTS.md` §4.4）。早先的草案在這裡示範了錯的寫法。

### 4.4 範例 D：T2 程式（鍵盤畫布，節錄）

```meow
@meow 8.0 for keyboard.canvas

cart {
  needs: cats draw kit pads rand save sfx time
  rate: 30
  pads: one
}

struct Lantern { x: num, gapY: num, passed: bool }

let W = 320
let H = 160
let CAT_X = 84
let GRAVITY = 420
let PUFF = -150

save { best: num = 0 }

state {
  phase: "ready" | "flying" | "over" = "ready"
  y: num = 80
  vy: num = 0
  score: num = 0
  lanterns: list<Lantern, 4>
}

fn reset() {
  state.phase = "ready"
  state.y = 80
  state.vy = 0
  state.score = 0
  state.lanterns.clear()
}

on start { reset() }

on press(p) {
  if state.phase == "over" { reset() } else {
    state.phase = "flying"
    state.vy = PUFF
    sfx.play("pop")
  }
}

on tick {
  if state.phase != "flying" { return }
  state.vy += GRAVITY * time.dt
  state.y += state.vy * time.dt
  if time.every(1.4) {
    state.lanterns.push({x: W + 20, gapY: rand.range(48, 112), passed: false})
  }
  for l in state.lanterns {
    l.x -= 96 * time.dt
    if !l.passed && l.x < CAT_X {
      l.passed = true
      state.score += 1
    }
    if l.x < -30 { state.lanterns.remove(l) }
  }
  if state.y < 8 || state.y > H - 8 {
    state.phase = "over"
    if state.score > save.best { save.best = state.score }
  }
}

view {
  draw.clear(kit.deck)
  for l in state.lanterns {
    draw.rrect(l.x, l.gapY - 60, 22, 30, 8, kit.accent)
  }
  draw.cat("mimimo", state.vy < 0 ? "puff" : "glide", CAT_X, state.y, 24)
  draw.number(state.score, W / 2, 20, {size: 18, color: kit.ink, align: "center"})
  a11y(L.score, {value: state.score})
}
```

這是節錄（省略了碰撞），完整的版本是 `CANVAS.md` §17.1。它沒有 `while`、沒有遞迴，所以是 T2；`state` 佔 4 + 1 + 4×3 = 17 格。

---

## 5. 型別與值

靜態型別、結構式、區域變數全推斷。只有 `fn` 參數（可省略，預設 `num`；著色器進入函式的輸入型別由 §10.2 的表決定）和 `state`／`save`／`params` 欄位需要寫型別。

| 型別 | 表示（slot = 8 位元組） | 說明 |
| --- | --- | --- |
| `num` | 1 格，CPU 上是 IEEE f64；GPU 上是 `float` | 唯一的數字型別。整數到 2^53 都精確。當索引用時向下取整。 |
| `bool` | 1 格 | 沒有 truthiness：`if n` 是 `E-TYP-003`。 |
| `vec2` `vec3` `vec4` | 2–4 格 | swizzle（`.xy`、`.rgb`）；`+ - * /` 逐分量。**向量與 `num` 混用時，`num` 會廣播成同維度的向量**（`uv * 9.0`、`accent * 0.85`、`1.0 - v`），這是語言規定的運算，不算隱含轉換；不同維度的向量相加減是 `E-TYP-001`。建構：`vec3(1.0)`（展開）、`vec3(v2, z)`。 |
| `color` | 4 格，直通 alpha 的 sRGB 0..1 | 字面量 `#…`。和 `vec4` 是不同型別，轉換要明寫（`vec4(c)`、`rgba(v.x, v.y, v.z, v.w)`）；`.rgb` 得到 `vec3`；`.r .g .b .a` 得到 `num`。在有 `kit.dark` 的宿主（`BakeViews`、`Live`），`color` 永遠是 4 格、只有一個值：`scheme(a, b)` 在運算式裡等於 `kit.dark ? b : a`，求值當下就解析，所以存進 `state` 的是解析後的那一個顏色，之後切換外觀不會變。在沒有 `kit.dark` 的 `BakeTheme` 烘焙期，`scheme(a, b)` 經由折疊保留為亮／暗顏色對，所有回傳顏色的純函式（如 `shade`、`mix`、`alpha`）對兩邊分別套用（`scheme(x, y)` 則取 `x` 的亮邊與 `y` 的暗邊）；任何需要單一顏色的位置（取通道／swizzle、`contrast`、`vec4(c)`、`==`/`!=` 或單色插槽，包含頂層 `let` 內）一律報 `E-SLT-003`。`kit { }` 區塊亦保留顏色對。 |
| `"a" \| "b"` | 1 格 | 封閉列舉，TS 寫法。成員字面量 ≤ 24 字元。和集合外的字面量比較是編譯錯誤 `E-TYP-006`，訊息列出全部合法值。子集規則見 §5.3。 |
| `str` | 1 格（常數池索引） | 只有字面量（≤ 120 個 Unicode 純量值、≤ 360 UTF-8 位元組；超長報 `E-LEX-002`）。不能串接、索引或從數字轉換。 |
| `text` | 1 + 4 格（模板 id + 最多 4 個 `num`） | 由 `fmt(模板, …)`、片語表 `L.*`，或（只在授予 `text` 能力的宿主）字串字面量產生，見 §5.3。只有 `draw.text`、`draw.textBox`、`draw.textWidth`、`draw.textMetrics` 和 `a11y` 的參數收它。 |
| `image` | 1 格（經驗證之資產表索引 `0..3`；`keyboard.theme` 在 MDL1 v3 為 `0..19`） | 不透明本機圖片控柄，只能由頂層 `let` 呼叫 `asset.image(...)`（能力 `asset`）取得，不可由數字建構、不可寫入 `state`／`save`（`E-TYP-001`）。見 §9.5。 |
| `[T; N]` | N × size(T) | 定長陣列，N ≤ 256，預設全零。 |
| `list<T, N>` | 1 + N × size(T) | 定容清單，N ≤ 256，只能出現在 `state`。見 §5.2。 |
| struct／記錄 | 欄位攤平 | 值語意，沒有參考、沒有別名。欄位 ≤ 16。核心預先定義標準粒子結構 `Particle = {x: num, y: num, vx: num, vy: num, age: num, life: num, size: num}`（7 格，供 `particles.step` 與 `draw.particles` 使用）。 |

型別巢狀深度 ≤ 4，任何一個值攤平後 ≤ 1024 格（§3.4）。

每個型別都有零值（0、`false`、`""`、零向量、透明、全零記錄、空清單），所以每個宣告都有初值。

沒有：`null`、隱含轉換（§5.3 列出的三種字面量規則與上表的純量廣播除外）、使用者定義的運算子多載、遮蔽（shadowing）。

**所有值都是攤平且定長的，所以 VM 在 `create` 之後不配置任何記憶體，沒有堆積也沒有 GC。**

### 5.1 值語意與「複製陷阱」

受 JS 訓練的模型會以為 `let g = state.pool[i]; g.x -= 1` 會改到池子。在喵嗚裡 `g` 是不可變的複本，所以這是編譯錯誤 `E-MUT-002`，fix 行會寫：「改成 `state.pool[i].x -= 1`，或用 `for g in state.pool { … }` 迴圈」。

規則：

- `let` 不可變，連欄位都不可變。`var` 是可變的區域複本。
- `for x in <place>`：`x` 是該元素的**別名**。位置可寫時（`on` 處理器裡的 `state.…`）別名可寫；在 `view` 裡唯讀。
- 函式參數一律傳值。函式要改某個元素時，直接寫 `state.…`，或把索引傳進去。8.0 沒有 `inout` 參數。

### 5.2 `list<T, N>`

| 操作 | 型別 | 說明 |
| --- | --- | --- |
| `len(xs)` | `num` | 純函式 |
| `xs.push(v)` | `bool` | 滿了回傳 `false`，不出錯。Studio 的 lint 會在回傳值被丟掉時提醒。 |
| `xs.remove(x)` | — | `x` 必須是外層 `for x in xs` 的別名。**延後到該迴圈結束**才壓實，保留順序。同一次迭代裡對同一個別名呼叫多次，和呼叫一次相同（冪等）。 |
| `xs.removeAt(i)` | — | 立即移除（保留順序）。正在迭代同一個清單時使用是 `E-MUT-004`。燃料按搬移的格數事前加收（§17.1）。 |
| `xs.clear()` | — | 同上，迭代中不可用。 |
| `xs[i]` | `T` | 越界讀取得到零值，越界寫入被忽略（§6.5）。 |

迭代同一個清單時 `push`、`removeAt`、`clear` 是 `E-MUT-004`，fix 行：「把 push 移到迴圈之後」；**此禁令沿呼叫圖遞移生效**——在 `for x in state.xs` 內呼叫任何會對 `state.xs` 做 `push`／`removeAt`／`clear` 的函式，會在呼叫點報 `E-MUT-004` 並印出呼叫鏈。`list<T, N>` 只能作為 `state` 欄位的頂層型別，不可巢狀（`list<list<…>>`、`[list<…>; N]` 或 `struct` 欄位內的 `list` 均報 `E-TYP-008`）。這些限制讓迴圈上界永遠是 N。

### 5.3 字面量、列舉子集與名字參照

早先的草案只說「沒有隱含轉換」，但姊妹文件的範例需要下面四條才能通過型別檢查。它們是規範。

1. **字串字面量的型別是只含它自己的列舉。** `"puff"` 的型別是 `"puff"`。`c ? "puff" : "glide"` 的型別是 `"puff" | "glide"`（兩個分支型別的聯集）；`let pose = c ? "puff" : "glide"` 的 `pose` 也是這個型別。
2. **列舉子集可以用在需要超集的地方。** 型別 `A` 的值可以賦給或傳給型別 `B`，只要 `A` 的每個成員都在 `B` 裡；任何列舉都可以用在需要 `str` 的地方。所以 `state.mood: "walk" | "sit" | "sleep"` 可以直接當姿勢傳給 `draw.cat`，`params` 裡的 `glyph` 可以直接傳給 `draw.icon`。反方向（超集給子集）是 `E-TYP-006`。
3. **字串字面量變成 `text`。** 只在兩個條件同時成立時：位置的型別是 `text`（`draw.text`、`draw.textWidth`、`a11y` 的第一個參數），而且宿主授予 `text` 能力。字面量要過安全閘門（§7 第 12 步）。沒有 `text` 能力的宿主在同樣的位置寫字面量是 `E-CAP-003`。變數、三元運算式的結果不適用這條（`text` 位置只收字面量、`fmt(...)`、`L.*`，或型別已經是 `text` 的值）。
4. **名字參照參數。** 有些宿主函式的參數不是值，而是「頂層某個宣告的名字」：`draw.sprite(s, …)` 的 `s` 必須是一個頂層 `sprite` 的裸名，`draw.shade(…, f)` 的 `f` 必須是一個可上 GPU 的頂層 `fn` 的裸名。這類參數在簽名裡寫成 `ref sprite`、`ref fn`。它們在編譯期解析成索引，不能存進變數、不能當一般參數傳、不能出現在運算式裡；寫了別的東西是 `E-TYP-002`。

陣列與記錄的 `==`／`!=` 是逐格比較（成本每格 1，§17.1）；`<` 等順序比較只給 `num`。

---

## 6. 名稱、狀態、函式、控制流程、事件

### 6.1 名稱與狀態

| 構造 | 生命期 | 可寫的地方 | 讀法 |
| --- | --- | --- | --- |
| `params { }` | 每次安裝／烘焙凍結 | 只有使用者的滑桿 | 裸名（`hue`） |
| 頂層 `let` | 每次烘焙或建立 VM 時算一次，之後凍結 | — | 裸名（`W`） |
| `state { }` | 程式執行期間 | `on` 處理器及其呼叫的函式 | `state.名字` |
| `save { }` | 跨執行持久（結構化 `MSB1`：≤ 32 欄位、攤平 ≤ 256 格 = 2 KiB，受本機 HMAC-SHA256 與 schema 雜湊驗證） | 同上 | `save.名字` |
| 區域 `let`／`var` | 區塊 | `var` 可寫 | 裸名 |
| `kit.*`、`device.*`、`motion.*`、資料命名空間 | 進入處理器或 view 時拍快照 | 唯讀 | `kit.accent` |

- **不准遮蔽**：重新宣告任何可見的名字是 `E-NAM-003`（Anka 研究把 42% 的 Python 失敗歸因於遮蔽）。
- `state.`、`save.` 的前綴是強制的。少了前綴的賦值（`score += 1`）是 `E-NAM-004`，fix 行直接給出 `state.score += 1`。
- `params` 的型別只能是 `num`、`bool`、`color` 或封閉列舉，最多 12 個；預設值必須是字面量（否則是 `E-EFF-004`），字串預設值與列舉成員同樣須通過安全閘門（§7 第 12 步）。`in lo..hi [step s]` 範圍語法只適用於 `num` 型別（`color` 無範圍語法），必須嚴格遞增（`lo < hi`）；若有寫 `step`，必須是數字且 `0 < s <= hi - lo`，違反任一條一律報 `E-TYP-001`。在合法範圍內，數值會被夾限至 `[lo, hi]` 並吸附至最近格點 `lo + k·step`（`k` 四捨五入）：**若宣告的預設值落在範圍外或偏離格點，檢查器會將其吸附並回報 `N-NRM-024`**（列出原值與吸附後的值；格式化器保留原始寫法），執行期由滑桿或呼叫端傳入的覆寫值則靜默夾限與吸附（非有限值、型別不符、超出列舉或未知名字的覆寫則忽略）。宿主可以把某個**指定名字**的列舉參數當成烘焙軸，對它的每個值各烘一次（8.0 只有 `deco.icon` 的 `glyph`，型別必須是 `Icon` 列舉子集，違反報 `E-TYP-006`，成員數 ≤ 32，超過報 `E-LIM-004`，`HOSTS.md` §11.2）；這種參數不出現在使用者的滑桿頁。範圍參數在靜態分析裡以宣告的 `[lo, hi]` 區間計算（所以 `for i in 0..peaks` 是有界的）。
- `state` 欄位的顯式初值運算式必須遵守頂層 `let` 的純運算規則（不得讀 `time`、`rand`、`kit.*`、`device.*`、資料命名空間、`state`／`save`，否則是 `E-EFF-004`；寫入則是 `E-MUT-003`），且所有顯式初值與存入動作計入 `on start` 交易的靜態燃料上界（若檔案沒有寫 `on start`，檢查器仍在 `state` 宣告處以合成啟動進入點計費；超預算報 `W-BUD-002`）。
- 頂層 `let` 的初值必須是純運算式。它**可以**依賴：字面量、`params`、其他頂層 `let`（不得循環，循環報 `E-REC-001`）、標準函式，以及由 `cart` 折疊出來的**宿主常數**（`pad.count`、`pad.rows`、`session.steps`）。它**不得**依賴 `time`、`rand`、`kit.*`、`device.*`、`box.*` 或任何資料命名空間（否則是 `E-EFF-004`）：這些值在執行中會變，而頂層 `let` 只算一次。要用到 kit 顏色的衍生值，寫成 `fn`。使用者動滑桿（改 `params`）時，所有頂層 `let` 重新求值，所以「常數」的意思是「在一次烘焙或一次 VM 生命期內不變」。

### 6.2 函式與效果

- 只有頂層 `fn`。沒有閉包、沒有函式值、沒有可變參數、沒有多載。最多 64 個。
- **呼叫圖必須是 DAG：任何層級都不准遞迴**（`E-REC-001`，訊息列出迴圈路徑）。使用者函式呼叫深度上限 16（葉函式為 1，`view`／`on` 不計入，超過報 `E-LIM-003`）。烘焙期求值另受合併巢狀深度上限 `EVAL_DEPTH` = 160（運算式、區塊與呼叫合計，超過報 `E-LIM-003`）約束。因此堆疊和暫存器大小是靜態的。
- 檢查器替每個函式推斷效果，使用者不用寫：

| 效果 | 定義 | 可以被誰呼叫 |
| --- | --- | --- |
| `pure` | 不寫 `state`／`save`，不呼叫 `rand`、`timer.after`／`every`／`cancel`／`clear`、`particles.step`、`sfx`、`haptic`、`draw`、`path`。讀 `state`、`save`、`time.*`、`timer.active`／`remaining`、`kit.*`、`device.*`、`motion.*`、`asset.width`／`height`、資料命名空間都是純的 | 任何地方（插槽、頂層 `let`、著色器另有可讀名字與迴圈限制） |
| `draws` | 呼叫了 `draw.*`（或呼叫了 `draws` 函式）；其中呼叫 `path.*` 的函式帶子標記 `draws(path)`，只能從 `draw.path(...) { … }` 區塊內可達，且不得混呼其他 `draw.*`（`E-EFF-008`） | 只有 `view` |
| `acts` | 寫 `state`／`save`，或呼叫 `rand`、`timer.after`／`every`／`cancel`／`clear`、`particles.step`、`sfx`、`haptic` | 只有 `on` |

- `view` 裡寫 `state` 是 `E-EFF-001`；`on` 裡呼叫 `draw.*` 是 `E-EFF-003`。同時具有 `draws` 和 `acts` 的函式是 `E-EFF-002`。
- **`view` 永遠是全函式**（任何層級、任何宿主）。這條規則同時給出：烘焙宿主可以只呼叫 `view`；每個程式都有海報（§8.5）。`view` 裡可以讀 `time.*`（讀取是純的）。

### 6.3 控制流程與終止

8.0 可用的構造：`if`／`else if`／`else`、`? :`、`for i in a..b`（半開、遞增）、`for x in 陣列或清單`、**`while expr { … }`**（CPU 端決定性燃料計帳）、`break`、`continue`、`return`。

`for i in a..b` 的上下界必須**靜態有界**，也就是折疊後屬於下列之一：

- 常數；
- 有範圍的 `param`（以最大值計）；
- `len(x)`（以容量計）；
- `min(e, K)`，K 是常數；
- 宿主常數：`pad.count`、`pad.rows`（由 `cart.pads` 折疊）、`session.steps`（由 `cart.steps` 折疊）。它們在檢查時就是數字。

不有界的 `for` 範圍是 `E-BND-001`，fix 行：「把上界包起來：`0..min(n, 64)`，或改用受燃料保護的 `while`」。單一 `for` 迴圈最多 4096 次（超過報 `E-BND-002`）；巢狀迴圈的乘積由燃料上界把關。

**區間分析與小數範圍：** 每個頂層 `let` 的區間依相依順序記憶化計算一次（對程式大小呈線性時間）。`for i in lo..hi` 以 IEEE binary64 的 `i += 1.0` 迭代直到 `i >= hi`；由於重複 binary64 加法可能與實數 `ceil(hi - lo)` 不同（例如 `-9.9..-3.9` 會執行 7 次而非 6 次），靜態迭代次數上界對可能通過的小數範圍沿用相同的 binary64 遞增步進計數（整數或明顯超限範圍走常數時間捷徑）。迴圈計數器 `i` 的靜態區間上界只有在 `lo` 為單一整數且最大 `hi` 為整數時取 `hi - 1`，其餘情況取最大 `hi` 本身（例如 `0.5..2` 會取到 `1.5`），確保靜態檢查與烘焙求值永不分歧。

`for x in 清單` 迭代的是迴圈開始時的元素；迴圈中 `remove(x)` 的元素仍會被走到（它到迴圈結束才真的消失）。

**`while` 迴圈與決定性燃料計帳：**
- **語法與型別**：`while cond { … }`，其中 `cond` 型別必須是 `bool`（否則 `E-TYP-003`）；區塊內允許 `break`、`continue`、`return`。
- **可用範圍**：允許出現在所有 **CPU 路徑**（`on` 處理器、`view`、純／動作／繪圖 `fn`、頂層 `let`、插槽）。**禁止出現在 GPU 著色器可達路徑**（硬體著色器編譯器 AGSL／GLSL ES 拒絕無靜態上界迴圈；著色器內使用 `while` 報 `E-SHD-002`）。
- **決定性燃料扣除**：編譯成 `MBC1` 時，每個 `while` 的條件評估與迴圈本體切為 basic block，**每一條回邊（back-edge）強制扣除 ≥ 2 燃料**（條件比較 `1` + 回邊跳躍 `1`，外加本體指令成本；即使是空的 `while true { }` 每圈也必扣 `2` 燃料）。
- **靜態與執行期互動**：
  - 不含 `while` 的進入點維持精確靜態最壞情況上界（`view`／插槽超限報 `E-BUD-001`、`on` 超限報 `W-BUD-002`）。
  - 含可達 `while` 的進入點：靜態檢查器仍檢查單次迭代是否已超出預算，並對 `Live` 進入點發出資訊性 `W-BUD-002`（標示動態迴圈行號與單圈成本）；在烘焙期（`BakeTheme`、`BakeViews`、海報）直接以確定燃料池實際求值——若耗盡燃料則於匯入／烘焙時確定性報 `E-BUD-001`（指出耗盡燃料的 `while` 行號）；在 `Live` 執行期，若 `on` 耗盡燃料則交易式回滾並記 `R-FUEL`；若 `view` 耗盡 `fuel_view` 則丟棄該格半成品清單、沿用上一格畫面（第 0 格用海報）並記 `R-FUEL`（計入連續 3 次錯誤暫停規則）。

**終止論證**：沒有遞迴；`for` 有常數上界，`while` 每條回邊嚴格遞減正整數燃料（≥ 2／圈），因此任何進入點必然在 `≤ floor(budget / 2)` 次回邊內決定性終止，絕不可能卡死宿主執行緒。

### 6.4 燃料

- 位元組碼切成 basic block，每個 block 有預先算好的靜態成本，**進入 block 時一次扣完**；只在回邊（back-edge）和呼叫處檢查。
- 成本跟資料大小有關的宿主呼叫（多邊形、文字、填色面積）在**動手之前**按大小加收。
- **成本表隨語言版本固定**（`cost 1`，§17.1）。同一份分享碼在每台裝置、每個 app 版本上的燃料行為相同。
- 檢查器算出每個進入點的**最壞情況燃料上界**：沿最貴路徑加總 block 成本，分支取最大值，迴圈乘上界，被呼叫者按函式記憶化後加入。算術用飽和的 `u64`。

| 進入點 | 靜態上界超過宿主預算時 |
| --- | --- |
| `view`、插槽、頂層 `let`、著色器函式 | **錯誤** `E-BUD-001`（這些地方需要全函式保證，烘焙不能在執行期失敗） |
| `on` 處理器（與 `state` 顯式初值） | **警告** `W-BUD-002`（最壞情況分析會高估；執行期燃料加上交易式回滾才是真正的防線。`state` 的顯式初值與存入計入 `on start` 交易；未寫 `on start` 時於 `state` 宣告處單獨計算） |

兩種訊息都指出最熱的迴圈所在行，並給一個具體的改寫建議。

- **繪圖指令數的靜態上界**（`E-BUD-004`）用同一套演算法：依序執行的敘述相加；`if／else` 互斥的分支取最大值（兩個各自獨立的 `if` 是相加，不是取最大）；迴圈乘上界。`a11y` 算 1 個指令。姊妹文件裡手算的「最壞情況」都照這個演算法。
- 面積**沒有**靜態上界（它取決於執行期的座標），只有執行期的 `R-AREA`。
- **VM 裡的執行期燃料才是權威。** 靜態上界是在 app 端算的，位元組碼是從 App Group 進到擴充套件的；不論宣告的層級是什麼，VM 都強制執行燃料、堆疊、繪圖指令數和面積上限。測試不變量：實測燃料 ≤ 靜態上界。

### 6.5 全算術（軟性錯誤）

為了讓烘焙和遊戲在匯入後不會因為算術而失敗：

| 情況 | 結果 |
| --- | --- |
| `x / 0`、`x % 0`、`mod(x, 0)` | 0 |
| `sqrt`、`log` 的負數引數；`log(0)` | `sqrt`／`log` 負數引數為 NaN → 正規化成 `0`；`log(0)` 為 `−∞` → 飽和成 `−1e15` |
| 任何 NaN | 正規化成 0 |
| 溢位 | 飽和到 ±1e15 |
| 陣列／清單越界讀取 | 零值 |
| 越界寫入 | 忽略 |

每一次軟性錯誤在 **Studio 的 lint 建置**裡計數並記下原始碼行（`W-RUN-001` 除以零、`W-RUN-002` 越界），會進入修復提示。擴充套件裡的 VM 不帶行號表，也不計數。這會藏住邏輯錯誤，是已知的取捨。

### 6.6 執行期錯誤與交易式處理器

8.0 的執行期錯誤只有三種：燃料用盡（`R-FUEL`）、繪圖清單滿（`R-DRAW`）、面積預算用盡（`R-AREA`）。後兩者只發生在 `view`，處理方式是**丟掉超出的指令**，view 照常結束。

`on` 處理器是交易：

1. 進入前，VM 複製**全部可變狀態**：`state` 區塊、緩衝中的 `save`、PCG32 的狀態。複製按格數計入這次事件的基本費（§17.1）。
2. 處理器裡的 `sfx`／`haptic` 請求和 `save` 寫入先放進緩衝區。
3. 正常結束：提交狀態，送出緩衝區。
4. 燃料用盡：還原第 1 步複製的全部內容（包括亂數狀態，所以回滾過的處理器不會「吃掉」亂數），**丟棄緩衝區**。`time.tick` 不屬於被回滾的狀態：tick 計數照常前進，下一格是下一個 tick。
5. 連續 3 次錯誤：宿主暫停程式，顯示宿主自己畫的卡片和診斷；畫布模式自動退回打字鍵盤。

### 6.7 事件、決定性計時器與時間

程式不擁有迴圈，宿主呼叫進入點。

| 事件 | 誰定義 | 何時 |
| --- | --- | --- |
| `on start` | 核心 | 載入或重設後一次 |
| `on tick`／`on tick(dt)` | 核心 | 固定頻率，由 `cart.rate` 宣告（12／24／30／60，受宿主上限限制；省略參數或帶 `dt: num = time.dt` 皆合法）。預設值見 `HOSTS.md` §2.3 |
| `on timer(e)` | 核心（`time` 能力） | 由 `timer.after`／`timer.every` 排程的決定性 tick 計時器到期時觸發；`e: {tag: TimerTag, count: num}` |
| `on pause`／`on resume` | 核心 | 宿主隱藏、閒置（背景動態場景可見時永不因省電停格） |
| `on press(p)`、`on release(p)`、`on touch(t)` | 宿主（`CANVAS.md` §7；`deco.pet` 的 `touch` 在 `HOSTS.md` §14.3） | 只有授予對應能力的宿主。`on action(a)` 保留，8.0 沒有宿主授予 |
| `view [名字]` | 核心 | 宿主需要一格畫面，或烘焙時刻 |

時間與決定性計時器由宿主餵入的 tick 驅動，VM 從不讀系統牆上時鐘（沿用 `mp_desk_step` 模型）：

| 名稱 | 型別／簽名 | 說明 |
| --- | --- | --- |
| `time.tick` | `num` | 整數計數，f64 表示，到 2^53 都精確 |
| `time.dt` | `num` | 常數 `1 / rate` |
| `time.t` | `num` | `tick * dt`，秒 |
| `time.rate` | `num` | 宣告的實際頻率 |
| `time.every(seconds)` | `bool` | 這一格是否跨過 `seconds` 的整數倍（`pure`） |
| `timer.after(tag, seconds)` | `(TimerTag, num) -> ()` | `acts`；排程單次計時器於 `max(1, round(seconds * time.rate))` 個 tick 後觸發 `on timer(e)`；同名 `tag` 覆寫重置，不堆積 |
| `timer.every(tag, seconds)` | `(TimerTag, num) -> ()` | `acts`；排程週期計時器，每 `max(1, round(seconds * time.rate))` 個 tick 觸發一次，`e.count` 自 1 遞增 |
| `timer.cancel(tag)`／`timer.clear()` | `(TimerTag) -> ()`／`() -> ()` | `acts`；取消單一或全部計時器 |
| `timer.active(tag)`／`timer.remaining(tag)` | `(TimerTag) -> bool`／`num` | `pure`；查詢計時器是否作用中與剩餘秒數（`ticks_left * time.dt`） |

- **計時器槽位上限與交易性**：每個程式最多 **8 個不同的 `TimerTag` 字串字面量**（編譯期映成槽位 `0..7`，超過報 `E-LIM-004`；`seconds` 夾限至 `[time.dt, 3600]`）。8 個計時器的內部狀態（共 16 格）納入 `on` 處理器的交易快照（`R-FUEL` 回滾時一併還原）。當程式未定義 `on tick` 或處於計時器等待期間，VM 將最近一個到期 tick 寫入 `MPLStepOut.wake_at_tick`（無排程時為 `0`），讓宿主精準休眠。
- **運動只有一種單位慣例：每秒，乘 `time.dt`。**
- **一格之內的嚴格決定性順序**：外部輸入事件 → 到期的 `on timer(e)`（依槽位 `0..7` 順序，每次觸發獨立享有 `fuel_event` 預算與交易回滾）→ `on tick` → `view`。負載高時宿主丟 `view`，不丟 tick；落後超過 5 格時丟棄積壓。
- 烘焙宿主沒有 `time` 能力；它們用 `clock`／`date`（以該時間軸項目的時刻為準）。Live 宿主的 `clock`／`date`／`motion` 是被記錄的環境輸入（§15）。
- `rand.*` 是放在 VM 狀態裡的 PCG32。種子由宿主在 `start` 時給，來源是系統亂數，**不得**來自任何打字衍生的熵。

---

## 7. 層級模型

層級是**推斷**的，從不由作者宣告：它是程式滿足其規則的最低層級。宿主有最高層級；超過是 `E-TIR-001`，訊息指出是哪一個構造把程式推上去，以及這個宿主最多到哪。

| 層級 | 名稱 | 多了什麼 | 終止保證 | 典型用途 |
| --- | --- | --- | --- | --- |
| T0 | `data` 資料層 | 只有舊的宣告區塊，加上 `cart`、`kit` | 沒有程式碼 | 所有 2.1–6.0 主題；`kit.meow` |
| T1 | `pure` 純算層 | `params`、`let`、`struct`、純 `fn`、插槽、產生器、`use` 綁定的著色器、`sprite`、沒有狀態的 `view` | 語法保證，且有靜態燃料上界 | 可調主題、著色器、小工具、動態島、鎖定畫面、圖示 |
| T2 | `live` 活動層 | `state`、`save`、`on`、`list`、`rand`、`timer`、`particles.step`、`sfx`、`haptic`、`motion`、輸入事件 | 語法保證；`on` 另有執行期燃料與回滾 | 畫布程式、動態桌布、桌寵、充電動畫、網頁遊樂場 |

`while` 不是獨立層級（取消原 T3 `free`）：它在 T1 與 T2 的任何 CPU 路徑都合法，終止由回邊燃料保證（§6.3）。含 `while` 的 T1 程式在烘焙宿主照樣烘焙，燃料耗盡就在匯入時確定性失敗（`E-BUD-001`），不會延到裝置上。

分類用的靜態檢查，依序：

1. 語法與巢狀上限（§3.4）。
2. 名稱解析、不遮蔽、確定賦值。
3. 型別、列舉字面量是否在集合內。
4. 效果（`pure`／`draws`／`acts`）與所在位置。
5. 呼叫圖無環。
6. `for` 迴圈上界有界；`while` 不在著色器可達路徑（`E-SHD-002`）。
7. 能力：用到的每個命名空間都必須是宿主會授予的（§8.2）。
8. GPU 污染（§10.3）。
9. 層級推斷，對照宿主最高層級。
10. 燃料、狀態格數、堆疊、繪圖指令數的靜態上界，對照宿主預算（§17）。
11. 展開與烘焙之後：既有的 schema 範圍、列舉、對比規則和離線安全閘門，照今天的方式跑在產出的 JSON 上（`crates/meowpuut-skin/src/ugc_schema.rs`、`crates/meowpuut-skin/src/ugc_safety.rs`）。
12. 所有字串字面量（含 `params` 預設值與列舉成員）、識別字與 sprite 調色盤過安全閘門（`E-SAF-001`、`E-SAF-002`）。**`E-SAF-001` 的正規化骨架**：emoji（含 ZWJ `U+200D`、變體選擇器 `U+FE0F`、鍵帽組合符 `U+20E3` 與旗幟標籤字元）直接比對原始字面量；網址（`://`、`www.`、`.com`/`.net`/`.org`/`.io`）、`@handle`、連續 7 位以上數字與禁用詞表，則先將字面量轉成正規骨架再比對——依序做 Unicode 15.1.0 NFKC 正規化、去除零寬／預設可忽略與雙向控制字元、將 `.` `@` `/` `:` 的常見形似字元折疊為 ASCII、把所有 Unicode 十進位數字（`Nd`）映成 ASCII `'0'`–`'9'`（其餘數字類字元仍計入連續 7 位數字規則）並轉小寫。禁用品牌／遊戲詞表由宿主透過閘門介面注入（`E-SAF-002`）。
13. **對輸出再過一次閘門。** 逐字面量的檢查擋不住拼接（「Ap」+「ple ID 已鎖定」）和執行期數字，所以：
    - `BakeViews` 宿主的輸出是有限的一批繪圖清單。每一份烘好的清單（以及每個程式的海報），把其中所有 `TEXT` 依「由上到下、同一列由左到右」的閱讀順序用空格接起來，對整串再跑一次字面量閘門；命中是 `E-SAF-003`。
    - 數字：`fmt` 的每個佔位符和 `draw.number` 最多印 6 位數（值夾在 ±999 999；`{:.N}` 的 N ≤ 2）；每個 view 的**數字字形**合計 ≤ 32 個（超過的文字指令被丟棄，`R-DRAW`）。上一點的串接檢查把連續 7 位以上的數字視為命中。
    - 圖像：對海報與每一份烘焙結果的像素做 QR 定位圖樣偵測（明暗交替比例 1:1:3:1:1，橫向與縱向各掃一次，找到 3 個就算命中），命中是 `E-SAF-004`。像素來自 app 用 GPU 重播器對該清單的那一次渲染（渲染一次並快取，匯入時讀回一次交給 Core `mpl_poster_qr_scan`）；裝置上不跑海報的 CPU 軟體光柵。Rust 參考光柵只用在測試與無 GPU 的烘焙工具。誤判率未驗證；它擋的是「把網址畫成 QR」這條路，不是內容審核。
    - 動態海報（§8.5）：每一幀的清單跑上面的文字串接檢查（Core `mpl_poster_motion_lists`），每一幀的像素跑 QR 偵測（Core `mpl_poster_motion_pack`）；像素同樣來自 app 的 GPU 重播器，Core 只收像素，不在裝置上光柵。
    - `Live` 宿主的畫面無法窮舉。匯入時用海報、「互動後預覽」（§8.5）各做一次上述檢查；Studio 的 lint 建置每 30 格抽樣一次。**誠實地說：這對 Live 宿主只是抽樣，不是保證。**

---

## 8. 宿主：能力與預算的宣告機制

### 8.1 宿主設定檔

每個宿主是 Rust 裡的一筆靜態資料（`meowpuut-script::host::HostProfile`）。姊妹文件新增或修改宿主時，就是在填這張表。位元組碼的驗證器和 VM 用同一份表的精簡版。

```rust
pub struct HostProfile {
    pub id: &'static str,            // "keyboard.canvas"
    pub aliases: &'static [&'static str],   // ["canvas"]
    pub max_tier: Tier,              // T0..T2（8.0）
    pub exec: Exec,                  // BakeTheme | BakeViews | Live
    pub caps: CapSet,                // 這個宿主會授予的能力
    pub events: &'static [EventSig], // 除了 start/tick/pause/resume 之外的事件
    pub views: ViewRule,             // 需要哪些具名 view、哪些可選
    pub cart_keys: &'static [CartKey],      // 這個宿主認得的 cart 鍵與值域
    pub space: ViewSpace,            // 邏輯座標：Fixed{w,h} 或 Box（以 pt 計）
    pub budgets: Budgets,            // §17 的那一列
    pub typing_signals: bool,        // 是否有任何打字衍生訊號
}
```

**授予矩陣的不變量（必須有編譯期測試）：逐面成立。**`typing_signals == true` 的宿主，其 `caps` 不得包含 `save`、`pads`、`touch`、`sfx`、`haptic`、`motion`、`particles`、`time`，`max_tier` 不得高於 T1；`asset` 是唯讀輸入、沒有輸出管道，可以授予打字宿主。這一條不變。`keyboard.theme` 另有三個「面」，它們不是腳本能力，而是編譯器產出的資料（`THM1`，見 [THM.md](THM.md)），各自的不變量如下：

| 面 | 能讀什麼 | 能輸出什麼 | 不變量 |
| --- | --- | --- | --- |
| frame | 打字衍生訊號（`energy`、`wpm`、`combo`、點擊位置、`idleAge`），**只在 GPU 與原生重播器** | 像素 | 沒有狀態、沒有 CPU 分支（§10.5 `E-TNT-001`）；點擊位置 1 s 後清除（§8.6 #5） |
| feel | 封閉輸入域：{事件種類、鍵角色}；位置只能沿用宿主既有的五聲音階／thock 對應 | THM `FEEL` 表選出的取樣與觸感圖樣 | 不接 energy、wpm、hit、亂數；帶出去的資訊不多於一般按鍵聲 |
| env | 宿主量化好的列舉（時段、季節、節日、天氣、溫度、電量、模式、欄位種類） | 只在烘焙時當 `pick` 的選擇子 | 腳本讀不到 env 值；一個欄位最多依一個 env 軸 |

- 新錯誤碼：`E-TNT-002`：受汙染的值流向 feel cue、env 選擇或 `save`。`E-ENV-001`：一個欄位依賴超過一個 env 軸（避免組合爆炸）。
- 論證（依 `CANVAS.md` §5.6、§5.7 重做）：frame 面的輸出只有像素，和今天的著色器輸入相同；feel 面只依 {事件種類、鍵角色} 選聲音，麥克風能收到的資訊和一般按鍵聲一樣多，通話或錄音時同樣靜音（`CANVAS.md` §5.7、T-07）；env 面的值是宿主量化的、腳本拿不到，也沒有寫出管道。三個面都沒有 `save`、網路、檔案、剪貼簿，所以「拿到打字訊號就拿不到輸出管道」在每一面都仍然成立。
- `host/table.rs` 的 const assert 改成逐面檢查：腳本能力照上面第一段；`FEEL` 與 `REACT` 是資料，不經過能力表，由 `E-TNT-002` 把關。以後任何功能（例如主題「成就」）想替打字宿主加持久化，這兩道檢查都會擋下來。

### 8.2 能力

能力就是命名空間。程式用了 `sfx.play`，就需要 `sfx`。

- **能力是推斷的。** `cart { needs: … }` 在輸入時可以省略；格式化器一定會把推斷出的集合寫回去（排序後、空白分隔）。匯入畫面用白話列出（「會用到：遊戲按鍵、音效、儲存 1 個數字」）。
- `needs` 少寫**不是錯誤**（格式化器補上，給 `N-NRM-020`；完全省略 `needs` 或 `cart` 本身是合法輸入，不留紀錄）；多寫是警告 `W-CAP-002`。`device` 預設授予、不必寫進 `needs`：若程式明寫 `device` 且有使用，不會給 `W-CAP-002`，格式化器會從正規形式的 `needs` 移除；若明寫 `device` 但未使用，比照其他能力給 `W-CAP-002`。
- 用了宿主不授予的能力是 `E-CAP-001`，訊息列出這個宿主**有**授予的能力，以及最接近的替代。
- 執行期：位元組碼標頭裡的能力集合只是資訊；**VM 的宿主呼叫表由宿主在 `create` 時給的遮罩建立**，驗證器拒絕遮罩之外的任何宿主呼叫指令。

8.0 的能力名（綁定，姊妹文件必須照用）：

| 能力 | 命名空間 | 性質 | 8.0 授予的宿主 |
| --- | --- | --- | --- |
| `draw` | `draw.*`、`box.*`、`a11y()` | 繪圖，只在 `view` | 除 `keyboard.theme`、`kit` 外全部 |
| `kit` | `kit.*` | 唯讀 token | 全部 |
| `device` | `device.*` | 亮暗、減少動態、低耗電、語系 | 除 `kit` 外全部（不必寫在 `needs`） |
| `cats` | `draw.cat(...)` 的第一方美術 | 封閉的姿勢表 | 有 `draw` 的宿主（要寫在 `needs`） |
| `time` | `time.*` | 固定 tick | Live 宿主 |
| `rand` | `rand.*` | 有種子的亂數 | Live 宿主 |
| `clock` | `clock.*` | 分鐘精度的時鐘 | `deco.*`、`keyboard.canvas` |
| `date` | `date.*` | 日期 | `deco.*`、`keyboard.canvas` |
| `battery` | `battery.*` | 電量（5% 一階）、是否充電 | `deco.*` |
| `session` | `session.*` | Live Activity 的狀態／步數／起訖 | `deco.island` |
| `text` | 自由文字字面量（§5.3 第 3 條） | 過安全閘門 | **只有烘焙的** `deco.widget`、`deco.island`、`deco.lock`、`deco.icon`。鍵盤宿主沒有；`deco.wallpaper`／`charge`／`pet` 也沒有 |
| `pads` | `press`／`release` 事件、`pad.*` | 位置，不是字元 | `keyboard.canvas` |
| `touch` | `touch` 事件、`touch.*` 輪詢與手勢 | 量化到 4 單位（`keyboard.canvas` 是 1 單位，第 4 點）；最多 5 根手指（編號 0–4）；`touch.force(id)`／`touch.hasForce` 只在 `keyboard.canvas`；事件帶穩定 `id` 與 down／move／up／cancel 相位；`touch.pinch`／`rotate`／`swipe` 由宿主算好後量化餵入（`CANVAS.md` §7.3） | `keyboard.canvas`、`web.playground`；`deco.pet`（只有 Android、只有點一下，`HOSTS.md` §14） |
| `save` | `save.*` | 結構化 `MSB1`：≤ 32 欄位、攤平 ≤ 256 格（2 KiB），本機 HMAC-SHA256 + schema 雜湊驗證，只存本機（§16.5a） | `keyboard.canvas`、`deco.wallpaper`、`deco.charge`、`deco.pet`、`web.playground` |
| `sfx` | `sfx.play`／`note`（封閉音色表）、`sfx.synth`（程序化合成 + ADSR） | 宿主限速、最多 8 聲部、音量上限 −12 dBFS（`CANVAS.md` §9.3） | `keyboard.canvas`、`web.playground` |
| `haptic` | `haptic.tap`、`haptic.pattern` | 宿主限速、序列 ≤ 16 段且 ≤ 2 秒（`CANVAS.md` §9.3） | `keyboard.canvas`、`web.playground`（只有支援 Vibration API 的瀏覽器） |
| `asset` | `asset.image`、`asset.width`／`height`、`draw.image` | 本機沙盒內容定址圖片：每程式 ≤ 4 張、解碼後合計 ≤ 宿主 `image_bytes`（§17.3）；只讀、程式拿不到像素（§9.5） | 所有有 `draw` 的宿主與 `keyboard.theme`（作為烘焙背景圖） |
| `particles` | `particles.emit`／`step`、`draw.particles` | 狀態池 ≤ 512 顆、每格 `step` 燃料按顆數事前加收 | Live 宿主 |
| `motion` | `motion.*` | 使用者選擇性開啟；只有低通濾波後的重力／傾斜向量，量化到 1/16 g、≤ 10 Hz，無原始樣本、無陀螺儀／磁力計／時間戳（`CANVAS.md` §7.5） | `keyboard.canvas`、`deco.wallpaper`（Android Live）、`deco.pet`、`web.playground`。**永不授予 `typing_signals` 宿主**（加速度計可推斷按鍵） |

`L.*`（片語表）不是能力，所有有 `draw` 的宿主都有。`draw.path`、`draw.blend`、`draw.textBox`／`textMetrics` 屬於 `draw` 能力；`timer.*` 屬於 `time` 能力；彈簧／2D 物理輔助（`spring`、`integrate`、`collide`，§11.2）是標準函式庫的純函式，不需要能力。各宿主的完整授予矩陣在 `HOSTS.md` §2.1，那張表必須和這一欄一致。

延後、8.0 不存在：`weather`、`steps`、`music`、`typing`（CPU 端的打字能量）、桌布上的 `touch`、`deco.*` 的 `sfx`／`haptic`。這些項目只要有人提出合理需求，就以「新能力 + 預算 + 安全規則」的形式補上，而不是拒絕。

永遠不會有（硬安全不變量，不放寬）：讀取打字內容或按鍵身分／標籤、在敏感／密碼欄位執行、網路、IPC、任意檔案路徑、剪貼簿、位置、通知內容、聯絡人、文件內容、相機／麥克風、原始感測器樣本、圖片像素回讀、`eval`、反射。

### 8.3 宿主清單（8.0）

| 宿主 id | 別名 | 最高層級 | 執行方式 | 規範在 |
| --- | --- | --- | --- | --- |
| `keyboard.theme` | `theme`、`keyboard` | T1 | `BakeTheme`：在主 app 編成 `THM1`（版型、配色、`MDL1` 片段、音效與觸感表、著色器庫），擴充套件只重播（目標，C2 起；現況見 `HOSTS.md` §5.5） | `HOSTS.md` §5、§6；[THM.md](THM.md)、[LAYOUT.md](LAYOUT.md) |
| `keyboard.canvas` | `canvas` | T2 | `Live`：VM + 繪圖清單（必須含 `view`，否則報 `E-TIR-004`） | **`CANVAS.md`**（設定檔摘要在 `HOSTS.md` §7） |
| `deco.widget` | `widget` | T1 | `BakeViews`：每個時間軸項目一份繪圖清單 | `HOSTS.md` §8 |
| `deco.island` | `island` | T1 | `BakeViews`：狀態 × 步數 × 呈現位置的矩陣 | `HOSTS.md` §9 |
| `deco.lock` | `lock` | T1 | `BakeViews` | `HOSTS.md` §10 |
| `deco.icon` | `icon` | T1 | `BakeViews`（烘成點陣圖） | `HOSTS.md` §11 |
| `deco.wallpaper` | `wallpaper` | T2（Android 即時）／降級烘焙（iOS） | `Live` 或 §8.5 | `HOSTS.md` §12 |
| `deco.charge` | `charge` | T2／降級烘焙 | 同上 | `HOSTS.md` §13 |
| `deco.pet` | `pet` | T2／降級烘焙 | 同上 | `HOSTS.md` §14 |
| `web.playground` | `playground`、`web` | T2 | `Live`：官網瀏覽器內的 `meowpuut-script-wasm` VM + WebGPU 重播器（無 WebGPU 時用 WebGL2，皆為 GPU）；任何宿主的程式都可在此以該宿主的設定檔模擬預覽 | `HOSTS.md` §18 |
| `kit` | — | T0 | `DataOnly`（只有資料；僅允許單一 `kit { }` 區塊） | `HOSTS.md` §15 |

檔頭裡寫別名會被正規化成完整 id（`N-NRM-003`）。未知的宿主是 `E-HST-001`，附 did-you-mean。

### 8.4 三種執行方式

**(a) `BakeTheme`。** `params`、`let`、插槽、產生器都在主 app 裡求值，時機是安裝時或使用者動滑桿時。`@meow 8.0` 直接降到 `MDL1`（目標是 `THM1`，[THM.md](THM.md)）；`theme.json` schema 2 只留給 `@meow 6.x` 相容路徑。

- 插槽是**烘焙期常數**：只能依賴 `params`、頂層 `let`、字面量、產生器的索引變數。用到 `time`、`rand`、資料命名空間或任何打字訊號是 `E-SLT-002`，訊息說明「這個欄位是烘一次的；會動的效果請寫進著色器」。
- 調色盤、版面、鍵帽圖例、所有做對比檢查的欄位，因此**永遠不可能**依賴時間或打字訊號。對比規則在發布／匯入時透過獨立取樣進入點驗證（由嵌入宿主提供產品對比規則）：
  - **共用預設值與單軸變動**：先以所有參數的預設值烘一次；接著依宣告順序**一次只變一個參數**，其餘維持預設值（不做聯合取樣）。
  - **取樣點**：每個有範圍的 `num` 參數取 8 個候選點——最小、最大、預設、以及中間 5 個等分點（`lo + (hi - lo) * k / 6`，`k = 1..5`）——各依 `step` 吸附並去重（且略過已烘過的預設值）；`bool` 取兩值；列舉取全部成員；沒有範圍的 `num` 與 `color`（文法只對 `num` 提供範圍語法，`color` 僅有預設值）維持預設值不另行展開。
  - **上限與預算**：總取樣次數上限為**該宿主的參數上限 × 8 次烘焙**（`keyboard.theme` 是 32 × 8 = **256 次**；列舉成員多時，窮舉總數可能撞到此上限），全部取樣共用一筆獨立的 **4 000 000 燃料**池（與編譯預算分開；烘焙失敗的嘗試同樣扣燃料）。達到 256 次上限或燃料用盡即停止，並回報 `W-CON-001`「未完整檢查」；預設值失敗、每個軸的第一個失敗值與未完整覆蓋分別回報 `W-CON-001`。使用者拖動滑桿時只烘目前值一次；取樣是匯入／發布（或放手驗證）時的獨立動作。
- 執行期的反應只走著色器輸入（§10）。

**(b) `BakeViews`。** `view` 是 `(資料快照, 時刻)` 的純函式。主 app 對每個需要的時刻或狀態求值，寫出**繪圖清單**（§16.4），存進 App Group。小工具擴充套件裡只有一個很小的原生重播器，沒有 VM。

- 宿主設定檔宣告有限的**烘焙軸**（時間軸項目、動態島的 `states × steps × 呈現位置`、亮／暗、尺寸）。矩陣在活動**開始時一次烘完**，因為狀態改變時 app 通常不在執行。一次烘焙的總預算、佇列與續傳規則在 §14.3 與 `HOSTS.md` §4.5。
- 需要保持新鮮的值（時鐘、倒數、進度）用宿主原生的自我更新指令，繪圖清單裡只放一個佔位指令（§16.4 的 `LIVE_*`）。
- 繪圖清單能否在 WidgetKit／Live Activity 擴充套件裡用 SwiftUI `Canvas` 重播，以及小工具擴充套件的記憶體上限（約 30 MB 只是論壇證據），都是「未驗證」。在實機驗證之前，規格同時規定**點陣圖後備**：app 用 Rust 的軟體光柵器把清單烘成 PNG。

**(c) `Live`。** VM 在工作執行緒上跑 `on` 處理器與 `view`，繪圖清單由宿主原生重播（沿用字景的離主執行緒模式：「按鍵永遠不等一格畫面」，`GlyphBackdrop.swift:5-11`）。

### 8.5 向下規則與海報

任何程式都可以在比較弱的宿主上呈現：

- **海報**：在主 app 裡建立 VM，種子固定為 `FNV-1a64(canonical 原始碼)`，環境固定為**規範的海報環境**（內建預設 kit、亮色、`device.locale = "zh"`、`reduceMotion = false`、`lowPower = false`；有 `clock`／`date` 的宿主固定為 2026-01-01 10:00），跑 `on start`，再跑 `cart.poster` 指定的格數（預設 0，最多 300；期間沒有輸入），然後呼叫一次 `view`，把繪圖清單存下來。因為環境是固定的，同一份原始碼在每台裝置上的海報相同。要顯示在使用者自己佈景裡的海報（小工具上、選單縮圖）另外用使用者的 kit 與外觀再烘一次，那一份不保證跨裝置相同。
- **互動後預覽**：海報沒有輸入，所以程式可以對海報畫一套、對使用者畫另一套。匯入畫面因此在海報旁邊多顯示一張：從海報的狀態接著跑 90 格，期間由宿主餵固定的合成輸入（第 10 格按下 pad 0 並在畫布中心 `touch` down，第 20 格放開，第 40–60 格從中心往右拖 80 單位），再呼叫 `view`。沒有輸入能力的宿主略過這一張。
- **動態海報**（`keyboard.canvas`、`web.playground`；`cart.posterLoop` 秒，0–6，預設 0 = 沒有）：選單海報格播放的無損動態 WebP，選單仍然不建立 VM。兩步：
  1. Core（`bake_motion_lists`）從海報狀態接著跑 `posterLoop` 秒的**循環合成輸入**：上一點的 90 格腳本重複執行，循環第 k 格（k ≥ 1）是腳本第 `(k − 1) mod 90 + 1` 格。腳本在第 60 格以前放開所有 pad 與觸控，所以每一輪開頭沒有任何按住的輸入（環繞狀態是「全部放開」）。`view` **每一格都呼叫**（閃爍限制器的時窗因此是邏輯時間，和實際遊玩相同），每 `max(1, round(rate / 15))` 格留一張清單（12 → 1、24 → 2、30 → 2、60 → 4），第 0 張就是靜態海報那張；每張的顯示時間是 `間隔 × 1000 / rate` 毫秒，以累計終點四捨五入，整圈剛好 `posterLoop` 秒。每張清單過 §7 第 13 步的文字檢查。
  2. 主 app 用自己的 GPU 重播器把每張清單畫成像素（長邊 480，畫布 320 × 160 → 480 × 240），交給 Core（`pack_motion`）：每幀過 QR 偵測（`E-SAF-004`，命中即匯入失敗），再對**循環播放的整串**（含最後一幀接回第一幀）做閃爍檢查——整幀平均與每個四分之一區塊（4 × 4 格中的每個 2 × 2）的相對亮度，從上一個極值起算變化 ≥ 0.1 且較暗的一側 < 0.8 算一次轉換，任一秒內超過 3 次閃爍就不出動態海報；超過 90 幀、編碼後超過 2 MiB、或整串沒有變化，也一樣只留靜態海報（不是錯誤，Studio 說明原因）。編碼是 `VP8X` + `ANIM`（無限循環）+ 每幀一個 `ANMF`（無損 `VP8L`，只存和前一幀不同的最小矩形、原點向下對齊到偶數，處置「不處置」、混合「不混合」）；同一串像素得到同一串位元組。
  隨 app 附帶的作品在建置時用同一個重播器烘好；Core 的測試鎖的是每幀的 `MDL1` 清單，不鎖像素。減少動態效果時選單只顯示靜態海報。
- 海報用於：分享預覽、選單縮圖、小工具上顯示某個畫布程式、iOS 上的「桌布」（iOS 沒有第三方動態桌布的介面）。
- **海報不是內容審核的依據。** 程式可以依 `time.tick`、`state`、`device.locale`、`kit.dark`、`device.lowPower` 分歧，兩張預覽都擋不住刻意的偽裝。所以檢舉附件一律附**完整原始碼**（它本來就是公開分享的東西），海報只是附圖。
- 沒有狀態的宿主**從不**自己跑 `start`；它們拿到的是 app 烘好的清單。

### 8.6 宿主必須遵守的義務（索引；每一條的規範位置在最右欄）

這些不是語言規則，但語言的安全論證依賴它們，所以列在這裡當作契約。每一條只有一個規範位置（最右欄）；其他文件提到時引用那個位置，不另訂規則。`SAFETY.md` 尚未撰寫，是 L4b 的交付物（§19）；在它寫出來之前，下表就是安全義務的索引。

| # | 義務 | 規範位置 |
| --- | --- | --- |
| 1 | 畫布模式只能由使用者透過專用控制項進入；腳本不能要求、排程或模擬進入。 | `CANVAS.md` §4.2 |
| 2 | 宿主擁有腳本畫不到、也收不到觸控的區域：上方橫條（退出、模式標示、暫停、檢舉、地球鍵）和底列（地球鍵原位、返回打字、重新開始）。系統要求鍵盤提供切換到下一個鍵盤的方法。 | `CANVAS.md` §3 |
| 3 | 畫布模式中不對文件插入任何東西，也不從文件讀任何東西。 | `CANVAS.md` §5.3 |
| 4 | pad 只要有畫，就是宿主畫的、**沒有字母**；`keys` 版面裡字形類指令畫不進 pad 的矩形；傳進 VM 的座標先量化：`keyboard.canvas` 到 **1 單位**（畫布模式沒有打字，`CANVAS.md` §5.3，4 單位的格子不保護任何打字資訊），其他宿主維持 4 單位。 | `CANVAS.md` §3.3、§6 |
| 5 | **敏感輸入框**（Android：四種密碼 variation、`IME_FLAG_NO_PERSONALIZED_LEARNING`、`TYPE_CLASS_PHONE`；iOS 由系統換成系統鍵盤）：拒絕畫布模式，並停止所有腳本執行和所有顯示點擊位置的視覺效果，包括舊的 `hitUV` 著色器。Android 的 `TYPE_CLASS_NUMBER` 欄位至少停用點擊位置效果。**另外，在任何輸入框**：最後一次點擊 1000 ms 之後，宿主把 `hitUV` 設成 `(-10, -10)`、`hitAge` 與 `pressAge` 設成 `1e6`，所以著色器無法把「最後按了哪裡」一直留在螢幕上（新舊著色器都適用）。任何未來對打字畫面的截圖或匯出功能同樣要排除這些效果。 | 本條；Android 細節在 `CANVAS.md` §4.5 |
| 6 | `sfx`、`haptic` 有獨立於燃料的速率上限（`sfx.play` 8 次／秒、`sfx.note` 16 次／秒、`haptic.tap` 8 次／秒），並服從靜音開關、低耗電、減少動態效果。Android 的 UGC `onDraw` 路徑目前不看省電模式，腳本必須看。 | `CANVAS.md` §9.3、§9.4 |
| 7 | **閃爍上限照 WCAG 2.3.1 的定義**：任何佔畫面 ≥ 25% 的區域，每秒最多 3 次「相對亮度變化 ≥ 10%，且較暗的一方 < 0.8」的轉換，飽和紅的轉換同樣計算。所有 Live 宿主（畫布、桌布、充電、桌寵）都由 Rust 端強制；著色器在匯入時取樣檢查。演算法在 §16.4a。 | §16.4a |
| 8 | 進入畫布前先釋放字景點陣圖、Metal pipeline、鍵帽圖集，並用 `os_proc_available_memory()` 確認餘裕（`GlyphBackdrop.swift:496-505` 的做法）；收到記憶體警告就結束並釋放。 | `CANVAS.md` §4.2、§16.2 |
| 9 | 每個執行或預覽程式的地方都有「檢舉」和「移除」。檢舉附完整原始碼，**永不**附輸入日誌，並清掉該喵罐的 `save`。本機封鎖有兩層：內容雜湊（只能防止同一份再匯入）與結構雜湊（把識別字與數字常數抹掉之後的 AST 雜湊，擋改名與改常數的變體）。第一次匯入或匯出前要接受條款。 | `CANVAS.md` §4.6 |
| 10 | 分享碼永遠不解鎖付費功能；沒有 app 內目錄；文案不說「app」。鍵盤擴充套件內不得出現行銷、廣告或購買（4.4），所以 §7 第 13 步的閘門（文字串接、數字、QR）對所有會出現在鍵盤上的畫面（包括海報）都要跑。 | 本條；§7 第 13 步 |
| 11 | `deco.*` 宿主的保留區：桌布在鎖定畫面上不畫字形類指令、在主畫面把它們裁出狀態列與導覽列；動態島的 compact／minimal 不得出現模仿相機／麥克風指示燈的小圓點。 | `HOSTS.md` §9.2、§12.4 |
| 12 | 硬安全不變量（不放寬）：任何能力都不得讓腳本讀到打字內容；敏感／密碼欄位不執行任何腳本；腳本沒有任何網路／IPC／任意路徑檔案 I/O；記憶體、燃料、閃爍上限由 Rust 端強制。新增能力的宿主實作一律附對應的否定測試。 | 本條；`HOSTS.md` §2.7 |
| 13 | `asset.image` 只從使用者明確挑選或第一方內建的本機圖片讀入；經由分享通道送出的圖片一律過伺服器圖片審查；程式拿不到像素。 | §9.5 |
| 14 | `motion` 預設關閉，由使用者在宿主 UI 逐個喵罐開啟；未開啟時 `motion.available == false`、向量為零。 | `CANVAS.md` §7.5 |

---

## 9. 元件模型

### 9.1 一個檔案 = 一個元件

- 沒有 `import`。一個 `.meow` 檔就是一個完整的元件，針對檔頭 `for` 指定的那一個宿主。
- Nyadeco（喵扮）的一套佈景（kit）是一個資料夾或分享包：數個各自獨立產生的元件檔，加上一個 `kit.meow`。
- 每個元件有以內容雜湊導出的 id（沿用既有的 `shared_<sha256 前 8 個 hex>`，`crates/meowpuut-skin/src/ugc_package.rs`），所以 kit 對元件的參照穩定且自動去重。

### 9.2 `cart { }`

宣告層區塊，每行 `鍵: 值…`。核心定義的鍵：

| 鍵 | 值 | 說明 |
| --- | --- | --- |
| `needs` | 能力名，空白或逗號分隔 | §8.2；格式化器維護 |
| `rate` | `12`、`24`、`30`、`60` | tick 頻率；只有 Live 宿主。預設值見 `HOSTS.md` §2.3 |
| `poster` | 0–300 | 海報前要跑的格數（§8.5） |

宿主專屬的鍵（值域只定義在一個地方）：`pads`（`CANVAS.md` §6.2）；`posterLoop`（§8.5、`HOSTS.md` §2.3）；`sizes`、`refresh`、`entries`、`states`、`steps`、`session`（`HOSTS.md` §2.3）。未知的鍵或非法的值是 `E-CRT-001`，附 did-you-mean 和這個宿主認得的鍵清單。整個 `cart` 區塊可以省略：`needs` 是推斷的，其餘鍵都有預設值。

### 9.3 kit token

各自分開產生的元件之所以能協調，是因為它們只引用**角色名**，不寫死顏色。

| `kit.*` | 型別 | UGC 調色盤欄位（`Sources/UgcTheme.swift:990-1003`） | 官方皮膚 token |
| --- | --- | --- | --- |
| `kit.deck` | `color` | `deck[0]` | `paper` |
| `kit.deck2` | `color` | `deck[1]`（沒有時等於 `deck[0]`） | `paper2` |
| `kit.bar` | `color` | `barBg` | `paper2` |
| `kit.ink` | `color` | `ink` | `ink` |
| `kit.inkSoft` | `color` | `inkSecondary` | `inkSecondary` |
| `kit.pill` | `color` | `pill[0]` | `pill[0]` |
| `kit.pill2` | `color` | `pill[1]` | `pill[1]` |
| `kit.pillText` | `color` | `pillText` | `pillText` |
| `kit.accent` | `color` | `accent` | `accent` |
| `kit.accent2` | `color` | 沒有；退回 `accent` | `stamp` |
| `kit.key` | `color` | `keyChar` | —（退回 `paper2`） |
| `kit.keyUtil` | `color` | `keyUtility` | —（退回 `paper2`） |
| `kit.keyText` | `color` | `keyText` | —（退回 `ink`） |
| `kit.border` | `color` | `keyBorder` | —（退回 `inkSecondary`） |
| `kit.radius` | `num`（pt） | 鍵帽 `r` | — |
| `kit.stroke` | `num`（pt） | 鍵帽 `border` | — |
| `kit.material` | 列舉 | `surface.material` | — |
| `kit.motif` | `str` | 第一個 motif 名 | — |
| `kit.font` | 列舉 `"system"\|"rounded"\|"serif"\|"mono"\|"pixel"` | `type.font` | — |
| `kit.dark` | `bool` | 目前外觀 | — |

- 每個顏色 token 都是亮／暗成對的，讀取時依外觀解析。
- 這張對照表在 Rust 裡**只有一份**（`host::kit_map`）。兩套既有的 token 詞彙本來就不一樣，這張表是它們唯一的橋。
- 解析順序：作用中的 kit（Nyadeco 是使用者的 `kit.meow`；鍵盤是目前主題**烘好的靜態調色盤**）→ 元件自己的 `kit { }` 後備值 → 內建預設。
- **kit 值只能來自靜態、烘好的資料，絕不能來自任何打字衍生的東西。** 否則打字能量可以從主題流進一個有 `save` 的宿主。
- **kit 管的是顏色、圓角、線寬、字型。版面節奏（間距、字級比例、陰影、動態曲線）不在 8.0 的 kit 範圍內**；`kit.material` 與 `kit.motif` 只供 `keyboard.theme` 的對照與 Studio 預覽使用，`draw.*` 沒有吃它們的參數。各自產生的元件在間距上不會自動一致，這是已知的限制。
- 在 `deco.*` 宿主，`kit { }` 區塊以外的程式層出現顏色字面量（sprite 調色盤另報 `E-SPR-002`），或 `draw.rrect` 的圓角 `r`、繪圖選項記錄的 `outline`／`width` 寫了數字字面量而非 `kit.radius`／`kit.stroke`（圓的半徑屬幾何而非圓角），檢查器在第一個字面量處給一則警告 `W-KIT-002`（附總數，不擋匯入）。「kit 遵循率」是評測指標之一（`AI_PROMPTS.md` §11）。
- `kit { }` 區塊裡只能出現上表的名字（未知鍵、重複鍵或型別錯誤一律報 `E-KIT-001`）；值用宣告層語法（顏色對、`22pt`、列舉字，`kit.dark` 唯讀不可設）。`kit.meow` 是一個 `for kit` 的 T0 檔案，**嚴格只含單一 `kit { }` 區塊**（寫 `cart`、主題區塊、第二個 `kit` 或缺少 `kit` 一律報 `E-TIR-001`）。

### 9.4 `sprite`

```
sprite snack 7x5 [kit.accent, kit.deck] {
  .11..1.
  1111.11
  1211111
  1111.11
  .11..1.
}
```

- `sprite` 項目用自己的詞法層（§3.2a），所以 `7x5` 與像素列不經過程式層的數字規則。
- 最大 16×16，每個元件最多 16 個。`.` 是透明，`1`–`7` 是調色盤索引。
- 在 `draw.sprite(snack, …)` 裡用裸名引用（§5.3 第 4 條的名字參照）。
- 調色盤項目必須是 `kit.*` 顏色 token（`E-SPR-002`）。這讓 sprite 自動跟著佈景走，也縮小了可畫內容的範圍。
- **誠實地說：離線檢查無法判斷一張 16×16 的圖是否令人反感或模仿商標。** 16 個 16×16 的 sprite 拼起來是 64×64 個模組，足以畫出低版本的 QR Code，所以 §7 第 13 步對光柵後的畫面做 QR 偵測。「檢舉／移除／封鎖」才是真正的控制手段。

### 9.5 `asset.image`（本機沙盒圖片）

```meow
@meow 8.0 for deco.widget
let photo = asset.image("img:9f2c4e1a0b7d3c5e6f8091a2b3c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6")
view small {
  draw.image(photo, 0, 0, box.w, box.h, {fit: "cover", radius: 16})
  draw.text(fmt("{}:{:02}", clock.hour, clock.minute), 16, box.h - 24, {size: 22, color: kit.ink})
}
```

| 項目 | 規則 |
| --- | --- |
| 取得 | 只能在**頂層 `let`** 呼叫 `asset.image(id)`（其他位置 `E-AST-003`）；`id` 必須是字串字面量，形如 `"img:" + 64 位小寫十六進位 SHA-256` 或 `"builtin:" + [a-z0-9_]{1,24}`（第一方內建圖，封閉表），否則 `E-AST-001`。`asset.image` 引數位置上形如 `img:` 的字面量是內容雜湊、不是使用者文字，免過 §7 步驟 12 的字面量安全閘門（`E-SAF-001`；十六進位常含 7 位以上連續數字）；其他位置的字面量與 `builtin:` 名稱照常檢查。每個程式最多 4 個不同 `id`（`E-AST-002`），編譯期映成槽位 `0..3`；`keyboard.theme` 的 P1 目標是 20 個、槽位 `0..19`（MDL1 v3，`HOSTS.md` §5.5a）。 |
| 型別 | `image`（§5），只能傳給 `draw.image`、`asset.width`、`asset.height`；不能存入 `state`／`save`、不能比較、不能從數字建構。 |
| 來源 | 只有兩種：使用者在宿主 UI 明確挑選的圖片（系統相簿挑選器／檔案挑選器，宿主不取得相簿權限），或第一方內建圖。挑選時宿主**重新編碼成 PNG（RGBA8、sRGB）**，去掉 EXIF／GPS／所有中繼資料，長邊縮到 ≤ 2048 px。`id` 是**像素 id**：`SHA-256("MEWIMG1\0" ‖ w:u16le ‖ h:u16le ‖ RGBA8 逐列)`（直通 alpha、由上而下、無填充，正是交給 `mpl_vm_image_encode` 的位元組）；容器不入 `id`，PNG 用真正的 deflate 壓縮，位元組不保證固定。存在 App Group（Android：app 私有目錄）的 `assets/<sha256>.png`，以像素 id 內容定址、去重。 |
| 宿主流程 | 平台硬體解碼器解碼挑選的檔案（長邊 ≤ 2048 px）成 sRGB RGBA8，交給 Core 的唯一編碼器（`mpl_vm_image_encode`）取得 PNG 與 `id`；平台不另寫編碼器、不直接存挑選的原檔。Core 要比對圖片與 `id` 時（匯入 PNG、`.meowcart` 內嵌圖），在該邊界解碼一次、對解碼後像素算像素 id；非 8 位元 RGBA 或邊長超過 2048 px 的 PNG 在此拒絕。之後宿主只依槽位綁定尺寸：槽位順序與 `ext_table.asset_ids` 相同（`mpl_vm_image_refs`／`mkd_image_refs`），以 `mpl_vm_set_images`／`mkd_build_from_meow_images` 傳每槽 `(w, h)`；`(0, 0)` 表示缺圖或略過。像素不進 Core，重播端取樣宿主為該槽位上傳的紋理。 |
| 執行期 | 宿主在 `create`／烘焙前依槽位解析圖片；解碼後 `w × h × 4` 合計必須 ≤ 宿主 `image_bytes`（§17.3），超過就在匯入時報 `E-AST-004`，不在裝置上才失敗。圖片只上傳成 GPU 紋理（Metal `MTLTexture`／Android `HardwareBuffer`／WebGPU texture），解碼由平台硬體解碼器完成。 |
| 缺圖 | 匯入的程式引用本機沒有的 `img:` 時，匯入畫面要求使用者挑一張替代圖或略過；略過的槽位由宿主畫中性灰底佔位圖（意圖中的領域行為，不是靜默後備），`asset.width`／`height` 回傳 `0`。 |
| 純函式 | `asset.width(i)`、`asset.height(i)` 回傳像素尺寸，`pure`。**沒有任何 API 回傳像素值**：圖片只能被畫出來，不能被程式讀取（防止把圖片當隱蔽資料通道）。 |
| 繪製 | `draw.image(i, x, y, w, h, opts?)`，選項 `{fit: "fill" \| "contain" \| "cover", src: vec4, alpha: num, radius: num, sampling: "linear" \| "nearest"}`；降為 `MDL1` 的 `IMAGE_DEF`（`0x4E`，每槽位每清單一次）與 `IMAGE`（`0x4D`）（§16.4）。 |
| 分享 | `MPT3` 分享碼只帶 `id`，不帶圖片位元組；`.meowcart` 可內嵌 ≤ 4 張 PNG（每張 ≤ 1 MiB）。任何經由分享、上傳、網站或 AI 產生器傳出的內嵌圖片，一律在伺服器端過圖片安全審查，未通過的不得傳播；本機自用不審查。 |

---

## 10. 統一的著色器子集

### 10.1 原則

著色器不是另一種語言。它是一個**被 `use` 綁定的純 T1 函式**：同一個解析器、同一個型別檢查器、同一套標準函式、同一套全算術規則。

```
deckShader @ 38% { use mist }
capShader @ 42% { use glaze }
```

「可上 GPU」的函式必須滿足（否則 `E-SHD-002`，指出違規的構造）：

- `pure`；
- 只用 `num`、`bool`、`vec2/3/4`、`color`，以及長度 ≤ 16 的定長陣列（函式本體及所有被呼叫函式內的**任何運算式位置**——包括區域變數、參數、頂層 `let`、索引基底、引數與陣列字面量——只要出現長度 > 16 的陣列均為 `E-SHD-002`）；
- 只呼叫 §11.1–11.3 的函式（§11.2 的物理／彈簧輔助除外）和其他可上 GPU 的函式；
- 迴圈上界是常數，每個像素的總迭代次數 ≤ 64（`E-SHD-004`）；
- **進入函式的靜態燃料上界（照成本表 `cost 1`，含所有被呼叫的函式）≤ 2 000／像素**，否則 `E-SHD-007`。迭代次數的限制擋不住不用迴圈的放大：16 層的倍增呼叫（`f1` 呼叫兩次 `f0`、`f2` 呼叫兩次 `f1`…）每像素是 32 768 次葉子運算。燃料上界把它擋下來，而一個 64 次迭代的 fbm（每次約 20 燃料，共約 1 300）仍然通過。2 000 這個數字對應的 GPU 負載沒有量過（未驗證）；
- 不用 `str`、`text`、`struct`、記錄字面量、列舉、`list`、`kit.*` 以外的命名空間。**唯一豁免**：`ease(kind, t)` 第一個引數的封閉集合字串字面量（`"in"`／`"out"`／`"inOut"`／`"spring"`／`"bounce"`）由發射器在編譯期展開，不算執行期字串，因此允許在著色器中使用；其他任何字串字面量仍報 `E-SHD-002`。

這套限制和 GLSL ES 1.0／AGSL／SkSL 的限制是同一組規則（常數上界的 `for`、沒有遞迴、沒有隱含轉換），所以「CPU 和著色器是同一種語言」是定義出來的，不是巧合。

### 10.2 輸入按名字綁定

進入函式的參數名取自封閉清單，任意子集、任意順序。名字寫錯是 `E-SHD-003`，訊息列出這個綁定點全部合法的名字。

| 綁定點 | 可用輸入（名字: 型別） |
| --- | --- |
| `deckShader` | `uv: vec2`、`time: num`、`accent: vec3`、`dark: num`，以及 GPU 專用的 `energy: num`、`hitUV: vec2`、`hitAge: num`、`wpm: num`、`combo: num`、`tapCount: num` |
| `capShader` | `keyUV: vec2`、`deckUV: vec2`、`time: num`、`isUtil: num`、`keyColor: vec3`、`accent: vec3`、`dark: num`，以及 GPU 專用的 `energy: num`、`pressAge: num` |
| `deckShader`，只在不編譯成 THM 的皮膚（內建、簽過名的皮膚包） | 再加 `deckSize: vec2`、`wordGap: num`、`keyEdge: num`、`keyKind: num`、`keySeed: num`，以及 GPU 專用的 `hits: [vec4; 8]`、`hitKeys: [vec4; 8]`、`stir: vec2`（`HOSTS.md` §6.3） |
| `draw.shade(x, y, w, h, f)`（`HOSTS.md` §3.1） | `uv: vec2`、`time: num`、`accent: vec3`、`dark: num`。**沒有**任何 GPU 專用輸入 |

- 這些名字和舊簽名的參數名相同（`crates/meowpuut-skin/src/ugc_safety.rs`），所以舊的 `float4 meowShader(float2 uv, float time, …)` 和新函式共用一條綁定規則。
- `energy` 是宿主平滑過的粗略打字能量：5 階、最多每秒更新 4 次、不含位置。它需要客戶端傳入新的 uniform，所以只在 `MSL`／`AGSL` 目標可用（§10.4）。
- 函式內讀到的 `params` 和頂層 `let` 被烘成常數；`kit.*` 顏色與 `kit.dark` 在 `MSL`／`AGSL` 目標變成 uniform。**`LEGACY` 目標的簽名是固定的，沒有地方放這些 uniform，所以在 `LEGACY` 下讀 `kit.*` 或呼叫 `scheme(...)` 是 `E-SHD-006`**；那裡的亮暗差異只能來自宿主給的 `accent`。
- **例外：**著色器進入函式的參數可以叫 `time`，即使 `time` 也是命名空間名。在這種函式裡 `time.*` 命名空間不可用。

### 10.3 GPU 專用污染規則

`energy`、`hitUV`、`hitAge`、`wpm`、`combo`、`tapCount`、`pressAge`、`hits`、`hitKeys`、`stir` 是**被污染的輸入**（`energy` 是打字時序衍生的訊號，早先的草案把它列成一般輸入，是錯的）。`hitUV` 是被按下的鍵的中心，在已知版面上等於鍵的身分。

- 宣告了任何污染輸入的著色器入口（被 `use` 綁定的函式），**只能**經由 `use` 綁定被 GPU 宿主呼叫；一般函式的參數即使和輸入同名，也只是普通參數，不算污染輸入。任何來自 `fn`、`on`、`view`、`let`、插槽的呼叫路徑是 `E-TNT-001`。
- 污染值可以往下傳給其他純函式（值流動沒問題）；它們唯一的出口是該函式回傳的顏色。
- CPU 後備（§10.5）對所有污染輸入一律餵 0（`hitUV` 餵 `(-10, -10)`、`hitAge`／`pressAge` 餵 `1e6`，與 §8.6 第 5 點逾時後的值相同）。所以 Android 鍵帽圖集、API < 33 的靜態圖這些會落地成點陣圖的東西，不含任何打字衍生的值。
- 執行期的逾時歸零見 §8.6 第 5 點。
- 結果：既有的著色器繼續可用，而精確的點擊位置永遠到不了 CPU 程式碼或儲存。

### 10.4 發射目標

Rust 發射器從帶型別的 AST 印出文字。三個目標：

| 目標 | 用途 | 輸出 |
| --- | --- | --- |
| `LEGACY` | **今天的客戶端，不用改** | 舊的交集方言：`float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { … }`（鍵帽是 `meowCapShader`），寫進 `surface.deckShader`／`keycap.capShader`。必須通過現行的 `validate_shareable_shader_obj`（`crates/meowpuut-skin/src/ugc_schema.rs`）；規則見下方「`LEGACY` 發射規則」。超出是 `E-SHD-005`。不支援 `energy`、`dark`、`kit.*`、`scheme`、`noise`、`noise2`（`E-SHD-006`）。 |
| `MSL` | 客戶端改用 FFI 取得完整函式之後 | Metal 函式本體，取代 `UgcMetalDeckView.swift:243-271` 的字串拼接 |
| `AGSL` | 同上，Android API 33+ | `half4 main(float2 fragCoord)` 包裝，取代 `UgcV4Engine.kt:269-308` 的拼接與 `atan2` 正則 |

**`LEGACY` 發射規則（規範）。** 現行驗證器的限制比「位元組數與 `for` 個數」多，發射器必須逐條配合：

| 現行驗證器的限制 | 發射器怎麼做 |
| --- | --- |
| 24–4096 位元組（`MAX_SHAREABLE_SHADER_BYTES`）；只有可列印 ASCII；沒有 `#`、`@`、引號 | 輸出只含一個函式 `float4 meowShader(...)`（或 `meowCapShader`）。**被呼叫的使用者函式一律內聯展開**（呼叫圖是 DAG，所以做得到）；展開後超過 4096 位元組是 `E-SHD-005` |
| 連續 7 位以上的數字被拒 | 常數一律印成最多 6 位有效數字的十進位（`3.14159`，不是 `3.14159265`）；烘成常數的 `params` 值同樣處理。印出來的任何數字 token 不會有 7 個連續數字 |
| 禁用 token：`while do goto discard sampler sampler2D texture texture2d device constant threadgroup kernel vertex fragment` | 使用者的區域變數名若等於這些字，或等於 C／Metal／GLSL 的關鍵字，發射時在後面加 `_`（`kernel` → `kernel_`），再有衝突就再加一個 |
| 最多 2 個 `for` | 內聯之後的 `for` 總數 ≤ 2，否則 `E-SHD-005` |
| 固定簽名，沒有 `dark`、`energy`、kit uniform | 用到它們是 `E-SHD-006`（§10.2） |

**`LEGACY` 的函式白名單。** §11.1 的全部函式都有原生對應。§11.2、§11.3 的函式照下表內聯成運算式；表上寫「不支援」的是 `E-SHD-006`：

| 喵嗚 | `LEGACY` 的寫法 |
| --- | --- |
| `remap(x, a0, a1, b0, b1)` | `(b0 + (x - a0) * (b1 - b0) / (a1 - a0))` |
| `wrap(x, lo, hi)` | `(lo + (x - lo) - (hi - lo) * floor((x - lo) / (hi - lo)))` |
| `lerpAngle(a, b, t)` | 用上一列的 `wrap` 把 `b - a` 折到 `[-3.14159, 3.14159)`，再乘 `t` 加回 `a` |
| `hash(n)` | `fract(sin(n) * 43758.5)`（受 `LEGACY` 6 位有效數字限制截斷常數；`MSL`／`AGSL` 照 §11.2 規範公式 `fract(sin(n) * 43758.5453123)` 發射；CPU／GPU 本來就不保證逐位元相同） |
| `ease("in" \| "out" \| "inOut", t)` | 多項式，直接內聯 |
| `ease("spring" \| "bounce", t)`、`noise`、`noise2` | 不支援（需要多個敘述或迴圈） |
| `rgb`、`rgba` | `float4(r, g, b, 1.0)`、`float4(r, g, b, a)` |
| `alpha(c, a)` | `float4(c.xyz, a)` |
| `shade(c, k)` | `k < 0` 時往黑混、否則往白混：`float4(mix(c.xyz, float3(step(0.0, k)), abs(k)), c.w)` |
| `hsl(h, s, l)` | 標準的三角波展開式，內聯 |
| `scheme(a, b)`、`kit.*` | 不支援（§10.2） |

`MSL`／`AGSL` 目標沒有這些限制：輔助函式印成真正的函式，`noise`／`noise2` 可用。§11.2 的物理／彈簧輔助（`spring`、`spring2`、`integrate`、`collideCircle`、`collideBox`、`bounce`）不論目標都不可上 GPU：發射器沒有它們，著色器可達路徑呼叫在檢查階段就是 `E-SHD-002`（CPU 路徑不受影響）。

對應表：

| 喵嗚 | LEGACY | MSL | AGSL |
| --- | --- | --- | --- |
| `num` | `float` | `float` | `float` |
| `vec2/3/4` | `float2/3/4` | `float2/3/4` | `float2/3/4` |
| `color` | `float4` | `float4` | `half4`（輸出時） |
| `let`／`var` | `float x = …;` | 同左 | 同左 |
| `for i in 0..K` | `for (int i = 0; i < K; i++)`，迴圈內 `float(i)` | 同左 | 同左（符合 GLSL ES 1.0 附錄 A 的迴圈形式） |
| `a % b`、`mod(a, b)` | `a - b * floor(a / b)` | 同左 | `mod(a, b)` |
| `atan2(y, x)` | `atan2(y, x)`（Android 端現有正則改成 `atan`） | `atan2(y, x)` | `atan(y, x)` |
| `c ? a : b` | `c ? a : b` | 同左 | 同左 |
| `x / 0` 等全算術 | **不保證**（GPU 不做檢查） | 同左 | 同左 |

規格固定的慣例：原點在左上；函式回傳直通 alpha；包裝層負責現有的夾限（rgb 0–1、底板 alpha ≤ 0.92，`UgcMetalDeckView.swift:330-372`）以及 AGSL 需要的預乘。

**不保證 CPU 與 GPU 逐位元相同。**著色器只是外觀，永遠不能寫 `state`。

錯誤由 Rust 前端回報，有行號和欄位，兩個平台一致；今天是各平台編譯器的原始字串。平台編譯器的訊息只留在內部日誌。

### 10.5 CPU 後備與成本

同一個函式可以由 VM 在低解析度逐像素求值。用途：Android 的鍵帽圖集（Android 今天不編譯鍵帽著色器）、API < 33 的靜態圖、烘焙宿主裡的著色器填色。

成本有明確上限：

| 項目 | 上限 |
| --- | --- |
| CPU 後備解析度 | 96 × 64；每像素燃料上界太高時依序降到 48 × 32、24 × 16（見下） |
| 更新 | **只烘一次**（安裝時或外觀改變時），不逐格重算；API < 33 也一樣 |
| `time` 輸入 | 固定為 0；污染輸入固定為 §10.3 的值 |
| 單次烘焙燃料 | 像素數 × 函式的每像素靜態上界 ≤ 2 000 000。這是 CPU 後備自己的預算，**不**和插槽的編譯預算共用 |

§10.1 把每像素上界限制在 2 000，所以 96 × 64 最壞是 12 288 000，會超過。規則是：選滿足「像素數 × 上界 ≤ 2 000 000」的最大解析度；24 × 16 × 2 000 = 768 000 永遠滿足，所以**任何通過 §10.1 的著色器都有 CPU 後備**，只是可能比較糊（降解析度時給 `W-SHD-002`）。早先的草案在這裡用 `E-SHD-007` 直接拒絕，會把合法的 64 次迭代著色器擋掉；`E-SHD-007` 現在只表示「每像素上界超過 2 000」。

`draw.shade` 的規定（細節在 `HOSTS.md` §3.1 與 `CANVAS.md` §8.7）：

- 每次 `view` 最多畫 1 個著色填色，計入面積預算。
- **每個喵罐最多 4 個不同的函式被當成 `draw.shade` 的目標**（靜態檢查，`E-LIM-004`）。沒有這條，程式可以定義幾十個函式輪流傳入，每個第一次出現都要烘一次。
- 在不能即時跑著色器的地方（iOS 的 Core Graphics 重播、Android API < 33、所有烘焙宿主），它是「烘一次的貼圖」。**貼圖在匯入時由主 app 烘好**（每個目標函式 × 亮／暗），以 RGBA8 存在封包旁邊的 `shade/` 目錄（96 × 64 × 4 = 24 KiB 一張，最多 8 張 = 192 KiB）；鍵盤擴充套件只載入，不做烘焙。
- Metal 填色如何和 Core Graphics 重播佇列合成，要等實機量測（未驗證）；在那之前 iOS 一律用貼圖。

### 10.6 舊的 C 風格內文

`float4 meowShader(float2 uv, …) { float x = …; for (int i = 0; i < 4; ++i) … }` 由一個小的 C 宣告前端解析成同一棵 AST：`T x = e;` 是 `var x: T = e`，標準形式的 C `for` 是範圍 `for`。解析成功的話，它得到真正的驗證（常數迴圈上界、每像素燃料上界、函式白名單、污染檢查），取代今天的 token 黑名單。這個前端接受舊方言實際在用的寫法：`float2/3/4` 建構、向量與純量混合運算（§5 的廣播）、`mix(vecN, vecN, float)`、`clamp(vecN, float, float)` 等 §11.1 的混合多載、`++i`／`i++`、`+=` 等複合賦值。**舊 C 風格前端屬於 L2 里程碑**；在 L1 階段尚未實作此前端，因此所有 `8.x` 檔頭的 C 風格著色器內文（含出貨中的 6.0 旗艦範例改換 `8.0` 檔頭）在 L1 一律報 `E-SHD-008`，該範例的解析與換檔頭相容驗收排在 L2（§18 測試 2、§19）。

解析失敗時照 C4：L 路徑與已安裝的主題退回原文貼入（`W-SHD-001`；6.x 檔頭在 L1 維持走凍結的 L 路徑不變）；N 路徑是 `E-SHD-008`。需要收集一批真實匯出的著色器來量測拒絕率（未驗證；L2 的出口門檻見 §19）。

---

## 11. 標準函式庫（純函式）

全部是裸名、全部 `pure`、CPU 與 GPU 語意相同（全算術除外）。向量版本逐分量。

**混合多載（規範）。** 下列函式的向量版本接受純量的「控制參數」，和 GLSL／Metal 一致；除此之外各參數的維度必須相同：

| 函式 | 允許的形狀 |
| --- | --- |
| `mix(a, b, t)` | `a`、`b` 同型（`num`、`vecN` 或 `color`）；`t` 是 `num`，或與 `a` 同維度的向量 |
| `clamp(x, lo, hi)` | `x` 是 `vecN` 時，`lo`、`hi` 可以都是 `num` |
| `min(a, b)`、`max(a, b)`、`mod(a, b)`、`pow(a, b)` | `a` 是 `vecN` 時，`b` 可以是 `num` |
| `step(edge, x)` | `x` 是 `vecN` 時，`edge` 可以是 `num` |
| `smoothstep(e0, e1, x)` | `x` 是 `vecN` 時，`e0`、`e1` 可以都是 `num` |
| `+ - * /` | 一邊是 `vecN`、另一邊是 `num` 時，`num` 廣播（§5） |

### 11.1 數學

```
sin(x) cos(x) tan(x) asin(x) acos(x) atan(x) atan2(y, x)       -> num
exp(x) log(x) pow(x, y) sqrt(x)                                -> num | vecN
abs(x) sign(x) floor(x) ceil(x) round(x) fract(x)              -> num | vecN
mod(a, b)                                                      -> num | vecN     // 等同 a % b：a - b*floor(a/b)，符號跟 b；b = 0 得 0
min(a, b) max(a, b) clamp(x, lo, hi)                           -> num | vecN
mix(a, b, t)                                                   -> num | vecN | color
step(edge, x) smoothstep(e0, e1, x)                            -> num | vecN
length(v) distance(a, b) dot(a, b)                             -> num
normalize(v)                                                   -> vecN
cross(a: vec3, b: vec3)                                        -> vec3
```

邊界定義（全算術 §6.5 適用於所有結果：NaN 轉 `0`、溢位飽和至 `±1e15`）：`round` 採遠離零的四捨五入（half away from zero）；`sign(0) = 0`；`step(e, x)` 在 `x < e` 時為 `0`，否則為 `1`；`smoothstep(e0, e1, x)` 以全除法計算 `t = clamp((x - e0) / (e1 - e0), 0, 1)` 再算 `t²(3 - 2t)`（`e0 == e1` 時除法得 `0`，結果為 `0`）；`normalize` 對零向量回傳零向量。超越函式的位元精確來源見 §15。

### 11.2 輔助

```
remap(x, a0, a1, b0, b1)        -> num        // 線性重新對應，不夾限；a0 == a1 時全除法得 0，回傳 b0
wrap(x, lo, hi)                 -> num        // lo + mod(x - lo, hi - lo)，落在 [lo, hi)
lerpAngle(a, b, t)              -> num        // a + t * (mod(b - a + π, 2π) - π)，走最短弧
ease(kind: "in" | "out" | "inOut" | "spring" | "bounce", t) -> num
hash(n)                         -> num        // 0..1，決定性
noise(x)                        -> num        // 一維 value noise，0..1
noise2(p: vec2)                 -> num
len(xs)                         -> num        // 陣列長度或清單目前的元素數
spring(x, v, target, k, d, dt)  -> vec2       // 一維阻尼彈簧一步：(新位置, 新速度)
spring2(p: vec2, v: vec2, target: vec2, k, d, dt) -> vec4   // 二維版：xy = 位置，zw = 速度
integrate(p: vec2, v: vec2, a: vec2, dt)          -> vec4   // 半隱式 Euler 一步：xy = 位置，zw = 速度
collideCircle(p: vec2, r, q: vec2, s)             -> vec3   // 圓對圓：xy = 推出法向，z = 穿透深度（不重疊時 0）
collideBox(p: vec2, r, b: vec4)                   -> vec3   // 圓對軸對齊矩形 b = (x, y, w, h)：同上
bounce(v: vec2, n: vec2, e)                       -> vec2   // 對單位法向 n 反彈，恢復係數 e
```

**2D 物理／彈簧輔助的規範公式（全部是 `pure`，只能在 CPU 路徑用，著色器裡呼叫是 `E-SHD-002`；不需要能力）：**

- 共同夾限：`k ∈ [0, 2000]`、`d ∈ [0, 200]`、`e ∈ [0, 1]`、`dt ∈ [0, 1/12]`、`r, s ≥ 0`。
- **`spring`**：`a = k * (target - x) - d * v`；`v' = v + a * dt`；`x' = x + v' * dt`；回傳 `vec2(x', v')`。`spring2` 逐分量相同，回傳 `vec4(x'.x, x'.y, v'.x, v'.y)`。
- **`integrate`**：`v' = v + a * dt`；`p' = p + v' * dt`；回傳 `vec4(p', v')`。
- **`collideCircle`**：`D = p - q`，`l = length(D)`，`depth = r + s - l`；`depth <= 0` 時回傳 `vec3(0)`；`l == 0` 時法向取 `(0, -1)`，否則 `D / l`；回傳 `vec3(n, depth)`。
- **`collideBox`**：`c = clamp(p, b.xy, b.xy + b.zw)`，`D = p - c`，`l = length(D)`；`l > 0` 時 `depth = r - l`、`n = D / l`（`depth <= 0` 回傳 `vec3(0)`）；`l == 0`（圓心在矩形內）時取四邊中最近的一邊，`n` 指向該邊外側，`depth = r + 到該邊距離`，四邊等距時依 左、右、上、下 順序取第一個。
- **`bounce`**：`vn = dot(v, n)`；`vn >= 0` 時回傳 `v`，否則回傳 `v - (1 + e) * vn * n`。
- 這些函式沒有隱藏狀態；剛體世界、碰撞配對與粒子池由程式自己放在 `state`（或用 `particles.*`，`CANVAS.md` §8.12），燃料照一般算術計。

**規範公式（L2 著色器發射器必須逐公式重現）：**

- **`hash(n)`**：`s = total(sin(n) * 43758.5453123)`，回傳 `s - floor(s)`（落在 `[0, 1)`）。
- **`noise(x)`**：`i = floor(x)`，`f = x - i`，`u = f * f * (3 - 2 * f)`，回傳 `hash(i) * (1 - u) + hash(total(i + 1)) * u`。
- **`noise2(p)`**：`(ix, iy) = (floor(p.x), floor(p.y))`，`(fx, fy) = (p.x - ix, p.y - iy)`，令 `h(dx, dy) = hash(total((ix + dx) * 127.1 + (iy + dy) * 311.7))`、`(ux, uy) = (fx²(3 - 2fx), fy²(3 - 2fy))`，先沿 `x` 混出 `bottom = h(0, 0)(1 - ux) + h(1, 0)ux`、`top = h(0, 1)(1 - ux) + h(1, 1)ux`，再回傳 `total(bottom * (1 - uy) + top * uy)`。
- **`ease(kind, t)`**：先將 `t` 夾限到 `[0, 1]`：
  - `"in"`：`t³`
  - `"out"`：`1 - (1 - t)³`
  - `"inOut"`：`t < 0.5` 時 `4t³`，否則 `1 - (2 - 2t)³ / 2`
  - `"spring"`：`1 - cos(4.5 * π * t) * exp(-6 * t)`
  - `"bounce"`（Penner out-bounce，`n1 = 7.5625`、`d1 = 2.75`）：`t < 1/d1` 時 `n1 * t²`；`t < 2/d1` 時 `n1 * (t - 1.5/d1)² + 0.75`；`t < 2.5/d1` 時 `n1 * (t - 2.25/d1)² + 0.9375`；否則 `n1 * (t - 2.625/d1)² + 0.984375`。

### 11.3 顏色

```
rgb(r, g, b)                    -> color      // 通道夾限至 0..1，alpha = 1
rgba(r, g, b, a)                -> color      // 通道夾限至 0..1
hsl(h, s, l)                    -> color      // h 自動 wrap 至 [0, 1)，s/l 夾限至 0..1，不透明
alpha(c: color, a)              -> color      // 換掉 alpha（夾限至 0..1）
shade(c: color, amount)         -> color      // amount 夾限至 -1..1；> 0 往白混、< 0 往黑混 |amount|，保留 alpha
scheme(light: color, dark: color) -> color    // 亮／暗成對（BakeTheme 烘焙期保留為顏色對）
```

`mix(c1, c2, t)` 在直通 alpha sRGB 空間逐通道（含 alpha）線性混合。

### 11.4 只在 CPU 可用（不可上 GPU）

```
contrast(a: color, b: color)                -> num     // WCAG 2 對比度（忽略 alpha）
ensureContrast(fg: color, bg: color, ratio) -> color   // 見下
hitBox(ax, ay, aw, ah, bx, by, bw, bh)      -> bool    // 軸對齊矩形嚴格重疊（僅邊界相觸不算命中）
hitCircle(ax, ay, ar, bx, by, br)           -> bool    // 嚴格重疊（dx² + dy² < (ar + br)²）
fmt(template: str, a?, b?, c?, d?)          -> text    // "{}"、"{:0N}"、"{:.N}"；最多 4 個 num
```

- `ensureContrast` 是固定步數的演算法：`ratio` 夾在 1–21；若 `fg` 已達標直接回傳，否則先試著往 `fg` 在 `bg` 同側的極端（`fg` 較亮時往白、否則往黑）推，若該極端達標就朝它二分，否則試另一極端，若兩端都達不到則回傳對比較高者；確認方向後對混合比例做**剛好 8 次**二分，回傳達標的上界混合值並保留 `fg` 的 alpha。沒有資料相依的迴圈，成本固定（§17.1）。
- `fmt` 的模板必須是字面量，並在**所有宿主**上完整解析成字面文字與佔位符：只接受 `{}`（先四捨五入印整數）、`{:0N}`（`N` 為 1–6，補零到 N 位）與 `{:.N}`（`N` 為 0–2，印 N 位小數）；**其他任何未成對或未知的 `{`／`}` 一律報 `E-TYP-002`**，且佔位符個數必須等於數字引數個數（最多 4 個，否則 `E-TYP-002`）。每個佔位符在輸出繪圖清單時最多印 6 位數，值夾在 ±999 999（§7 第 13 步）。
- 在沒有 `text` 能力的宿主（鍵盤，以及 `deco.wallpaper`／`charge`／`pet`），`E-CAP-003` 只檢查模板的字面文字段（不含佔位符本身），其中**不得含有字母或 CJK**，只能有數字、空白和 `: / . , - + % x`；要顯示詞語就用片語表 `L.*`（封閉、已在地化成繁中／英／日、由宿主提供，清單在 `HOSTS.md` §3.4）。

### 11.5 核心命名空間

`time.*` 與 `timer.*`（§6.7）、`kit.*`（§9.3）、`asset.*`（§9.5）；宿主命名空間 `draw.*`（含 `draw.path`、`draw.blend`、`draw.textBox`、`draw.textMetrics`、`draw.image`、`draw.particles`）、`path.*`、`particles.*`、`touch.*`、`motion.*`、`sfx.*`、`haptic.*` 的簽名規範位置是 `CANVAS.md` §7–§9，所有宿主共用同一份簽名；以及：

```
rand.next()            -> num     // [0, 1)
rand.range(lo, hi)     -> num     // [lo, hi)
rand.int(lo, hi)       -> num     // 整數，含兩端
rand.chance(p)         -> bool
device.scheme          : "light" | "dark"
device.reduceMotion    : bool
device.lowPower        : bool
device.locale          : "zh" | "en" | "ja"
```

`rand.*` 的效果是 `acts`（它改變 PRNG 狀態），所以只能在 `on` 裡用。`view` 裡需要「看起來隨機」的值請用 `hash(i)`。

`device.*` 與 `kit.*` 在 Live 宿主是**被記錄的輸入**（§15）：使用者在程式執行中切換深色模式或打開低耗電時，宿主送一筆環境事件，下一次進入處理器或 `view` 時值才改變。

### 11.6 給宿主 API 的簽名慣例（姊妹文件必須遵守）

1. 命名空間.動詞，camelCase：`draw.rrect`、`sfx.play`。
2. **沒有「影響下一個呼叫」的狀態式修飾**（沒有 `draw.stroke()`、`draw.anchor()`、`draw.gradient()` 這種）。外框、漸層用獨立的動詞或選項記錄。唯一的狀態是明確成對的 `draw.push()`／`draw.pop()` 變換堆疊。
3. 參數順序固定：**幾何 → 顏色 → 選項記錄**。呼叫一律使用位置引數（`HOSTS.md` §3.1 繪圖函式的顏色形式參數名統一為 `c`），不支援具名引數（在引數邊界寫成 `name: expr` 會報錯並給出位置引數改寫與完整簽名；引數內的三元運算子 `?:` 照常解析）。
4. 少用的參數放在最後一個**選項記錄**裡：`draw.text(t, x, y, {size: 12, color: kit.ink, align: "center"})`。選項記錄在呼叫處必須寫成記錄字面量（傳入變數是 `E-TYP-001`），每個欄位都有預設值，可以省略；未知的欄位是 `E-TYP-011`，附合法欄位清單。
5. 每一個封閉集合的字串參數（姿勢、圖示、音色、觸覺強度、motif）都宣告成列舉型別，寫錯是編譯錯誤並列出全部合法值。
6. 文字對齊必須由選項保證（`align`、`baseline`），並提供 `draw.textWidth(t: text, size) -> num`（`draw` 能力、`pure`）；字型用 Rust 內建的進位寬度表，讓 Swift、Kotlin、Rust 三個重播器量出相同的寬度（可行性未驗證）。早先的草案把它叫 `text.width`，但 `text` 是保留的型別名，那個寫法依 §4 的文法無法解析。
7. 名字參照參數寫成 `ref sprite`、`ref fn`（§5.3 第 4 條），而且函式參照放在幾何**之後**：`draw.shade(x, y, w, h, f)`。
8. 所有幾何參數在編碼進繪圖清單之前夾限（§16.4），宿主 API 不必各自規定。

---

## 12. 診斷

### 12.1 格式

診斷文字是**英文**（它會被貼進任意的外部 LLM），Studio 的介面再包一層在地化說明。每一則：

```
E-NAM-001  line 31, col 6: unknown name `socre`
   31 |   if socre > save.best { save.best = state.score }
      |      ^^^^^
  expected: a local, a `state.` field, a top-level `let`, a param or a builtin
  did you mean: `state.score` (state, line 12)
  fix: replace `socre` with `state.score`.
```

契約：

- 穩定代碼；行與欄；原始碼行加 caret；`expected`；`did you mean`（跨內建函式、區塊名、欄位）；**剛好一句** `fix`。
- 上限類錯誤同時印出量測值或上界、以及預算，並指出熱點：

```
E-BUD-001  line 40: `view` worst case is 131 400 fuel; budget for keyboard.canvas is 40 000
   hot spot: line 42 `for i in 0..600` x line 43 `for j in 0..12`
  fix: lower the loop bounds, or compute this in `on tick` and store the result in state.
```

- 所有互相獨立的錯誤與警告一次回報，合計上限 **10 則**（若警告已填滿上限，後續錯誤可頂替警告，使呼叫端看見停止檢查的原因）；`N-NRM` 正規化紀錄分開存放、上限 **32 則**。超出上限被省略的獨立訊息數記於 `Report::dropped`（重複訊息與大括號不平衡後的連鎖抑制不計入），並於文字與 JSON 輸出顯示。Python 風格、沒有大括號的縮排區塊只給**一則** `E-SYN-002`（"blocks need { }"）。
- **位置資訊**：每一則診斷保存原始輸入的位元組範圍（`Span`）；文字渲染採用 1 起始的 Unicode 純量欄號（超長行以 120 字元視窗節錄），結構化報告／JSON 同時提供 1 起始的純量與 UTF-16 欄號及原始位元組偏移。
- **修復建議（did-you-mean）與報告契約**：編譯器處理的是不可信輸入，did-you-mean 最多比較 256 個長度 ≤ 64 字元的候選；1 字元名字不猜、2–5 字元允許編輯距離 1、6 字元以上允許距離 2，且要求首字相同（除非僅大小寫差異或單次相鄰換位）；宣告初值不建議自身，強制替換式 `fix` 僅用於編輯距離 1 的候選（顏色不符則建議具體 `kit.*` token 或色碼字面量）。所有公開進入點（`check`、`format`、`fold`、`expand`、`compile`）在**成功時亦回傳完整 `Report`**（保留警告、`N-NRM` 紀錄與 `dropped` 計數），且僅在靜態檢查成功（`reached >= Checked`）時附上 `CheckedSummary`（層級、能力、`needs`、狀態／存檔格數、上界、參數中繼資料）。

### 12.2 修復迴圈

Studio 的「複製修復提示」按鈕打包：完整腳本、診斷、Studio lint 的軟性錯誤與執行期錯誤（含行號）、語法卡中與出錯代碼相關的片段、以及一句「請在一個 meow 區塊裡回傳完整修正後的腳本」。設計目標是兩輪內有效（修復的收益集中在前兩輪；未驗證）。

### 12.3 代碼目錄

前綴：`E-` 錯誤、`W-` 警告、`N-` 資訊（正規化）、`R-` 執行期。代碼一旦發布就不改意義。

| 代碼 | 意義 |
| --- | --- |
| `E-VER-001` | 不支援的檔頭版本 |
| `W-VER-002` | 檔頭版本 ≥ 9.0 但內容是舊文法，照舊路徑處理（§2.2） |
| `E-VER-003` | 檔頭是已廢棄、從未出貨的 `@meow 7.x` 草稿（§2.2、§2.4）。不解析內容；`fix` 行要求改寫成 `@meow 8.0`。和 `E-VER-001` 不同，這一則是 AI 修得了的，會進修復提示（`AI_PROMPTS.md` §8.3） |
| `E-HST-001` | 未知的宿主 |
| `E-LEX-001` | 非法字元（含全檔任何位置的雙向控制字元） |
| `E-LEX-002` | 字串未結束或超過 24 字元 |
| `E-LEX-003` | 數字後面緊貼未知的單位 |
| `E-LEX-004` | 顏色字面量格式錯誤 |
| `E-LIM-001` | 原始碼超過大小上限 |
| `E-LIM-002` | token 數超過上限 |
| `E-LIM-003` | 區塊／運算式／呼叫巢狀太深，或烘焙期合併深度超過 `EVAL_DEPTH`（160） |
| `E-LIM-004` | 函式、參數、sprite、字面量、`draw.shade` 目標函式、`sfx.note` 音色組合等數量超過上限 |
| `E-LIM-005` | 型別巢狀太深、單一值攤平後超過 1024 格，或折疊期工作記憶體超過上限 |
| `E-SYN-001` | 預期某個 token |
| `E-SYN-002` | 區塊需要 `{ }` |
| `E-SYN-003` | 大括號或括號不平衡 |
| `E-SYN-004` | 未知的頂層項目（附 did-you-mean，含舊區塊名） |
| `E-SYN-005` | `if`／`for` 標頭裡的記錄字面量要加括號 |
| `E-SYN-006` | 運算式不能單獨當敘述 |
| `E-SYN-007` | 比較運算子不能串接 |
| `W-SYN-008` | 腳本在某一行結束，後面的內容被忽略（列出被丟掉的區塊數，§4 補充規則 6） |
| `E-NAM-001` | 未知的名字 |
| `E-NAM-002` | 未知的欄位或方法 |
| `E-NAM-003` | 重複宣告／遮蔽 |
| `E-NAM-004` | 狀態欄位缺 `state.`／`save.` 前綴 |
| `E-NAM-005` | 使用了保留字或命名空間名 |
| `E-TYP-001` | 型別不符（預期 X，得到 Y） |
| `E-TYP-002` | 引數個數或型別錯誤（印出簽名） |
| `E-TYP-003` | 條件必須是 `bool` |
| `E-TYP-004` | 沒有隱含轉換（提示明確寫法） |
| `E-TYP-005` | 並非所有路徑都回傳／回傳型別不符 |
| `E-TYP-006` | 列舉字面量不在集合內（列出全部） |
| `E-TYP-007` | `str` 不能串接、索引或從數字轉換（提示 `fmt`） |
| `E-TYP-008` | `list` 只能出現在 `state` |
| `E-TYP-009` | 顏色不能相除（提示 `scheme(a, b)`） |
| `E-TYP-010` | 陣列字面量長度與宣告不符 |
| `E-TYP-011` | 選項記錄有未知欄位 |
| `E-MUT-001` | 對 `let` 賦值 |
| `E-MUT-002` | 修改不可變的複本（複製陷阱，§5.1） |
| `E-MUT-003` | 在 `view` 或純函式裡寫入 |
| `E-MUT-004` | 迭代中對同一個清單 `push`／`removeAt`／`clear` |
| `E-EFF-001` | `view` 寫 `state`／`save` |
| `E-EFF-002` | 函式同時 `draws` 又 `acts` |
| `E-EFF-003` | `on` 裡呼叫 `draw.*` |
| `E-EFF-004` | 頂層 `let` 依賴了不允許的名字（`time`、`rand`、`kit.*`、`device.*`、資料命名空間），或 `params` 預設值不是字面量 |
| `E-EFF-005` | `rand.*` 用在 `on` 以外的地方（提示 `hash`） |
| `E-EFF-006` | `draw.translate`／`rotate`／`scale`／`alpha`／`clip`／`blend` 用在 `draw.push()` 之外 |
| `E-EFF-007` | `draw.push`／`draw.pop` 不成對（靜態可判斷的情況） |
| `E-EFF-008` | `path.*` 用在 `draw.path(...) { … }` 區塊外，或區塊內呼叫其他 `draw.*`／巢狀 `draw.path` |
| `E-AST-001` | `asset.image` 的 `id` 不是字面量，或不符合 `img:<64 hex>`／`builtin:<name>`（§9.5） |
| `E-AST-002` | 一個程式引用超過 4 張不同圖片 |
| `E-AST-003` | `asset.image` 不在頂層 `let` 的初值 |
| `E-AST-004` | 解碼後的圖片位元組合計超過宿主 `image_bytes`（§17.3） |
| `E-SAV-001` | `save` 欄位超過 32 個或攤平超過 256 格，或含不可儲存的型別（`text`、`image`、`list`） |
| `E-SAV-002` | 執行期：`MSB1` 存檔驗證失敗（MAC、schema、喵罐雜湊或值域不符，§16.5a）；存檔重置為宣告初值 |
| `E-REC-001` | 遞迴（列出迴圈路徑） |
| `E-BND-001` | 迴圈上界不是靜態有界 |
| `E-BND-002` | 單一迴圈超過 4096 次 |
| `E-TIR-001` | 程式的層級超過宿主上限 |
| `E-TIR-002` | 這個宿主沒有這個事件或 view 名（列出有的） |
| `E-TIR-003` | 保留構造 `loop`、`match`、`import` 在 8.0 不可用（`while` 可用，§6.3） |
| `E-TIR-004` | 缺少宿主要求的 view |
| `E-CAP-001` | 用了宿主不授予的能力 |
| `E-CAP-003` | 這個宿主沒有自由文字；請用數字模板或 `L.*`（fix 行給出最接近的片語） |
| `W-CAP-002` | `needs` 列了沒用到的能力 |
| `E-CRT-001` | `cart` 有未知的鍵或非法的值 |
| `E-KIT-001` | 未知的 kit token |
| `W-KIT-002` | `deco.*` 元件在 `kit { }` 之外寫了顏色、圓角或線寬的字面量（不會跟著佈景變） |
| `E-SPR-001` | sprite 尺寸或列寬錯誤 |
| `E-SPR-002` | sprite 調色盤必須是 `kit.*` 顏色 |
| `E-SLT-001` | 插槽出現在不接受插槽的位置 |
| `E-SLT-002` | 插槽依賴執行期的值（欄位只烘一次） |
| `E-SLT-003` | 插槽的型別與位置不符（例如單色位置給了顏色對，或整數位置給了非整數值） |
| `E-SLT-004` | 插槽缺少這個位置需要的單位後綴，或把單位寫在大括號內（`fix` 行給出確切改寫，§3.1） |
| `E-GEN-001` | 產生器不在 `layers`／`motifs`／`rigs` 裡 |
| `E-GEN-002` | 展開後超過該區塊的數量上限（展開途中就停） |
| `E-BUD-001` | `view`／插槽／著色器的靜態燃料上界超過預算 |
| `W-BUD-002` | `on` 處理器的靜態上界超過預算 |
| `E-BUD-003` | 狀態格數超過預算 |
| `E-BUD-004` | 靜態繪圖指令數上界超過預算，或烘焙產物超過 `views/` 的大小上限 |
| `E-BUD-002` | 閃爍檢查被呼叫端取消或逾時：主題尚未判定，不是通過 |
| `E-BUD-005` | 位元組碼或常數池超過上限 |
| `E-SHD-001` | `use` 指向不存在的函式，或回傳型別不是 `vec4`／`color` |
| `E-SHD-002` | 函式不可上 GPU（指出構造） |
| `E-SHD-003` | 未知的著色器輸入名（列出合法名） |
| `E-SHD-004` | 每像素迭代次數超過 64 |
| `E-SHD-005` | `LEGACY` 輸出超出舊限制（內聯後的位元組數、`for` 數） |
| `E-SHD-006` | 這個發射目標不支援該輸入或函式（`LEGACY`：`energy`、`dark`、`kit.*`、`scheme`、`noise`、`noise2`、`ease` 的 `spring`／`bounce`） |
| `E-SHD-007` | 著色器每像素的靜態燃料上界超過 2 000 |
| `E-SHD-008` | 8.x 檔頭的 C 風格著色器內文無法解析（N 路徑沒有原文貼入的後備） |
| `E-SHD-009` | 舊著色器的 `for` 上界不是 ≤ 64 的整數字面量（只檢查新匯入，C4a） |
| `E-SHD-010` | 著色器在匯入取樣時超過閃爍上限（§16.4a） |
| `W-SHD-001` | 舊著色器內文無法解析，改走原文貼入路徑（只在 L 路徑與已安裝的主題） |
| `W-SHD-002` | CPU 後備降到較低的解析度 |
| `E-TNT-001` | GPU 專用輸入流向 CPU 呼叫路徑 |
| `E-TNT-002` | 打字衍生的值（`energy`、`wpm`、`combo`、`hit`、`rand`…）流向 `feel` 的 cue 或 `env` 的 pick |
| `E-ENV-001` | 同一個調色盤欄位組被兩個以上的 env 軸挑選 |
| `E-ENV-002` | 某個 env pick 下，文字色對底色的對比低於 4.5:1 |
| `E-FLK-001` | 時間軸或環境動畫每秒閃爍超過 3 次（編譯時重播實際畫面逐像素量測） |
| `E-FLK-002` | 著色器隨時間（或打字）變化的速度無法證明在限制內，或含不連續運算無法界定（訊息會說怎麼改寫成平滑版本） |
| `E-SAF-001` | 字面量（含 `params` 預設值與列舉成員）被安全閘門擋下（emoji 測原文；URL、`@handle`、品牌／遊戲名、7 位以上數字採正規骨架比對） |
| `E-SAF-002` | 識別字命中品牌／遊戲名清單 |
| `E-SAF-003` | 烘好的畫面或海報裡，文字依閱讀順序串接後被閘門擋下，或出現連續 7 位以上的數字 |
| `E-SAF-004` | 烘好的畫面或海報裡偵測到 QR 定位圖樣 |
| `E-SAF-005` | 動態島的 compact／minimal 呈現裡有模仿系統指示燈的小圓點（`HOSTS.md` §9.2） |
| `W-SAF-006` | （Studio）鎖定畫面或動態島上，`bolt` 圖示旁的數字不是從 `battery.level` 算出來的 |
| `W-CON-001` | 參數範圍內某些取樣不符合對比規則，或取樣因達 256 次上限／4 000 000 燃料上限而未完整檢查（§8.4 a） |
| `E-PKG-001` | 分享碼損毀或檢查碼不符 |
| `E-PKG-002` | 分享碼超過長度上限 |
| `E-IMP-001` | 匯入時給的主題參數覆寫無效 |
| `E-IMP-002` | 匯入的主題被舊解析器或產品驗證器拒絕 |
| `W-IMP-001` | 匯入時找到多份腳本 |
| `W-IMP-002` | 舊主題正規化調整了匯入的值 |
| `W-IMP-003` | 產品驗證器對匯入的主題給出提醒 |
| `W-IMP-004` | 轉出的 theme.json 不帶只有原始碼才有的區塊（`feel`、`hint`、`env`）；原始碼照樣保留，編成 THM 時有效 |
| `N-NRM-001`–`024` | 正規化紀錄（含 `N-NRM-024` 參數預設值吸附至格點／範圍，§13） |
| `W-A11Y-001` | （Studio）畫布、小工具、動態島、鎖定畫面的 `view` 沒有呼叫 `a11y` |
| `W-A11Y-002` | （Studio）同一次 `view` 執行了第二次 `a11y`，已忽略 |
| `W-RUN-001` | （Studio）除以零 |
| `W-RUN-002` | （Studio）索引越界被夾限或忽略 |
| `W-RUN-003` | （Studio）`push` 的回傳值被丟掉且清單曾經滿過 |
| `R-FUEL` | 處理器燃料用盡，已回滾 |
| `R-DRAW` | 繪圖清單已滿，多的指令被丟掉 |
| `R-AREA` | 面積預算用盡，多的指令被丟掉 |
| `R-DRW-001` | `draw.path` 的第一個動詞不是 `path.move`，這條路徑指令被丟掉 |
| `E-KDL-001` | `keyboard.theme` 的某一行有鍵盤不認得的鍵或值 |
| `W-KDL-002` | `keyboard.theme` 的某個設定合法，但鍵盤繪製清單（MDL1）還沒有畫出來；只當提示顯示，不算失敗 |
| `E-OUT-001` | 未知的基底服裝 id，或 `gar:` 服裝在這台裝置上沒有烘焙 |
| `E-OUT-002` | 服裝的部位和 `wear` 不符，或不適合 `for` 指定的貓咪 |
| `E-OUT-003` | 未知的版型參數，或數值超出 0..1 |
| `E-OUT-004` | 同一部位有兩件服裝，或層疊不在服裝表的相容清單內 |
| `E-OUT-005` | 區域沒有布料、未知的區域或未知的布料 |
| `E-OUT-006` | `sway`、`shade`、`depth` 或 `print` 變換的數值超出範圍 |
| `E-OUT-007` | 布料每像素的燃料上限超過 1200，或迭代超過 32 次 |
| `E-OUT-008` | 布料超過四種 |
| `E-OUT-009` | 缺少 `outfit` 區塊或其中的欄位，或 `wear` 的數量不在 1..6 |
| `E-OUT-010` | 烘焙後的服裝超過單件預算 |
| `E-OUT-011` | `print` 超過一個，或該區域不接受印花 |
| `E-PAT-001` | 版片輪廓未封閉、不是以 `path.move` 開頭、邊沒有線段，或使用了未宣告的邊 |
| `E-PAT-002` | 版片輪廓自交 |
| `E-PAT-003` | `seam` 或 `pin` 指到未知的版片、邊或骨骼，或該部位不允許的骨骼 |
| `E-PAT-004` | 縫線兩邊的長度相差超過 2 % |
| `E-PAT-005` | 一條邊屬於多條縫線 |
| `E-PAT-006` | 版片、縫線、固定點、動詞或點太多，或單一版片太大 |
| `E-PAT-007` | 未知的 `body.*` 名稱 |
| `E-PAT-008` | 未知的位置、區域或布料，或版片缺少 `region`、`cloth` 或 `place` |
| `E-PAT-009` | `cloth` 的值超出範圍，或該部位不允許這個預設 |
| `E-PAT-010` | 縫合後的版片不連通，或縫線造成非流形邊 |
| `E-BAKE-001` | （烘焙器）垂墜後縫線仍未合攏 |
| `E-BAKE-002` | （烘焙器）垂墜後的服裝離開該部位的毛皮殼層範圍 |
| `E-BAKE-003` | （烘焙器）布料拉伸超過 1.15 |
| `E-BAKE-004` | （烘焙器）蒙皮後的穿模檢查未通過 |
| `E-BAKE-005` | （烘焙器）每一種網格解析度下都超過預算 |
| `E-STU-001` | （Studio）元件含有屬於其他元件的區段或檔頭 |
| `E-STU-002` | （Studio）修改後的程式和目前版本相同 |

`W-RUN-*` 與 `R-*` 在修復提示裡的格式（一行一則）：

```
W-RUN-003  line 27: `push` returned false 14 times (list `state.stars` was full, capacity 8)
W-RUN-001  line 40: division by zero 3 times
R-FUEL     on tick: out of fuel 2 times (budget 40 000); hot spot: line 52 `for g in state.gates`
R-AREA     view: area budget exhausted (384 units) at line 88; 12 ops dropped
```

---

## 13. 正規化（寬鬆前置處理）

原則：**宣告層寬鬆，程式層嚴格。** 既有的寬鬆正規化器（`crates/meowpuut-skin/src/ugc_normalize.rs`）繼續默默修補宣告行。程式層只做下表列出的、**無損的拼寫修正**，每一次都留下一則 `N-NRM` 紀錄；除此之外一律報錯，絕不猜測語意。

| 代碼 | 寫成 | 正規形式 |
| --- | --- | --- |
| `N-NRM-001` | 圍欄區塊、前後的聊天文字 | 取出含 `@meow` 行的區塊（既有行為） |
| `N-NRM-002` | `@meow v8`、`@meow 8` | `@meow 8.0` |
| `N-NRM-003` | `for canvas`、`for widget`… | 完整宿主 id |
| `N-NRM-004` | 頂層 `const`、`var` | `let` |
| `N-NRM-005` | `function f(a, b)`、後面接大括號區塊的 `def f(a, b):` | `fn f(a, b)` |
| `N-NRM-006` | `===`、`!==`、`and`、`or`、`not` | `==`、`!=`、`&&`、`\|\|`、`!` |
| `N-NRM-007` | `float2/3/4(...)`（程式層） | `vec2/3/4(...)`；舊著色器區塊內維持 `float*` |
| `N-NRM-008` | `Math.sin`、`math.sin`、`Math.PI` | `sin`、`3.14159`（6 位有效數字；`LEGACY` 著色器不能有 7 位以上的連續數字，§10.4） |
| `N-NRM-009` | `i++`、`i--`、`++i` | `i += 1`、`i -= 1` |
| `N-NRM-010` | `for (let i = a; i < b; i++)`（只有這個形狀；`<=` 則上界加 1） | `for i in a..b` |
| `N-NRM-011` | `40%` 後面不是運算元 | `0.4` |
| `N-NRM-012` | 同一行兩個敘述沒有分隔 | 拆成兩行 |
| `N-NRM-013` | `elif`、`elseif` | `else if` |
| `N-NRM-014` | 運算式位置的 `if c { a } else { b }` | `c ? a : b` |
| `N-NRM-015` | 尾端逗號、多餘的 `;` | 移除 |
| `N-NRM-016` | 型別註記 `float`、`int`、`number`、`boolean`、`string` | `num`、`num`、`num`、`bool`、`str` |
| `N-NRM-017` | `enum("a", "b")` 當型別 | `"a" \| "b"` |
| `N-NRM-018` | `on tick()`、`on start()` | `on tick`、`on start` |
| `N-NRM-019` | `needs { a b }`、`needs: a, b` 寫在頂層 | 移進 `cart { needs: a b }` |
| `N-NRM-020` | `needs` 漏列能力 | 補上 |
| `N-NRM-021` | 插槽的單位寫在大括號裡（`${x * 1%}`、`${45deg}`） | 不修；報 `E-SLT-004` 並在 `fix` 行給出確切改寫（如 `${45}deg`）；目錄保留代碼、不發射為 `N-` 紀錄 |
| `N-NRM-022` | `needs: haptics` | `haptic` |
| `N-NRM-023` | 彎引號 `“ ”` 當字串定界符 | `"`。全形括號、全形冒號、HTML 實體**不修**，報 `E-LEX-001` 並在 fix 行寫出該換成哪個 ASCII 字元；全檔雙向控制字元亦不修、報 `E-LEX-001` |
| `N-NRM-024` | `params` 預設值超出宣告範圍或偏離 `step` 格點 | 檢查與烘焙時夾限並吸附至最近格點 `lo + k·step`，於訊息列出原值與吸附值（格式化器保留原始寫法） |

**格式化器**（`mpl_format`）印出唯一的正規形式：檔頭一律明寫 `@meow <major>.<minor> [base …] for <完整宿主 id>`（省略 `for` 時補上預設 `keyboard.theme`）；2 格縮排、一行一個敘述、註解不保留（舊 C 著色器原文除外；`layout { }` 裡行首的 `//@mew ` 行是 Core 的規則，不是註解，照原文留在原處、一行一條，縮排跟著周圍的行，LAYOUT.md §14.5）、項目順序固定（`cart`、`kit`、`params`、`struct`、`let`、`sprite`、`deckShader`／`capShader` 以外的宣告區塊、`save`、`state`、`fn`、`deckShader`／`capShader`、`on`、`view`）。通過靜態檢查時，格式化器會將推斷的 `needs` 寫回 `cart`（並移除隱式授予的 `device`，§8.2）。著色器區塊排在 `fn` 之後，這樣 `use mist` 會出現在 `fn mist` 的後面。8.x 檔頭的區塊結束 `}` 同一行後出現程式碼維持報錯，不在本正規化表內修補（未來若提供 6.0→8.0 升級路徑，該升級正規化器可修補並必須回報）。匯出與雜湊之前一律先格式化，所以等價的程式得到相同的雜湊，也給模型乾淨的 few-shot 素材。`format(parse(format(x))) == format(x)` 是測試不變量。

---

## 14. 分享碼與封包

既有事實（`crates/meowpuut-skin/src/ugc_package.rs`）：封包**沒有簽章**；每個已安裝主題有 `integrity.json`（逐檔長度與 SHA-256），每次載入都驗；`MPT2-` = `"MPT2-" + base64url_nopad(sha256(canonical_json)[0..4] ‖ canonical_json)`，上限 24 KiB；`decode_share_code` 在沒有 `MPT2-` 前綴時也接受 `@meow` 腳本文字；封包裡未被引用的檔案會被拒絕，副檔名有白名單（`names.rs:78-89`）。

### 14.1 三種分享形式

| 形式 | 內容 | 何時用 |
| --- | --- | --- |
| **原始碼文字**（` ```meow ` 區塊） | 正規格式的 `.meow` 原始碼 | 首選。人看得懂、LLM 改得動。 |
| `MPT2-…`（不變） | 烘好的 `theme.json` | 沒有 8.0 構造的主題（C5）；或把 T1 主題「壓平」給舊版 app（會失去 `params`） |
| `MPT3-…`（新） | `"MPT3-" + base64url_nopad(sha256(src)[0..4] ‖ src)`，`src` 是正規格式原始碼的 UTF-8 | 含程式碼的元件，方便一鍵複製 |

- `MPT3-` 的長度上限是 44 KiB（原始碼上限 32 KiB × 4/3，加前綴與餘裕）。解碼器沿用 `MPT2-` 的寬容規則：前綴可在文字任意位置、跳過 ASCII 空白、遇到第一個非 base64url 字元就停。
- **分享的永遠是原始碼，絕不是位元組碼。** 理由：位元組碼難以驗證，Lua 和 Luau 也因此拒收外來位元組碼；原始碼是使用者看得到、改得動的東西。
- 解碼之後一律重新走完整管線（§14.3），和今天「解碼後重新匿名化、重新驗證」的做法一致。
- 舊版 app 遇到 `MPT3-` 會怎樣是「未驗證」，L1 必須測。預期是回報「expected MPT2-…」的錯誤（`ugc_package.rs:204`）。

### 14.2 安裝後的檔案

| 元件種類 | 安裝目錄的內容 | 誰讀 |
| --- | --- | --- |
| 鍵盤主題（T0／T1） | **和今天完全一樣**：`theme.json` + 資產 + `integrity.json`。原始碼另外存在主 app 私有的 `sources/<id>.meow`，不進主題封包（否則會撞上「未被引用的檔案」規則，也會讓舊擴充套件多讀東西）。 | 鍵盤擴充套件（Swift 自己解析 `theme.json`，`Sources/UgcTheme.swift:1378-1417`） |
| 含程式碼的元件（喵罐） | 安裝目錄：`cart.json`（id、宿主、語言版本、成本表版本、能力、海報資訊）、`program.meow`（正規原始碼）、`integrity.json`、烘焙產物（`views/*.mdl`、`views/index.json`、`poster.mdl`、`shade/*.rgba`）。**除了 `program.meow`，其餘全部是本機從原始碼導出的。** | 主 app；小工具擴充套件只讀 `.mdl` |
| 本機編譯產物 | `program.mbc`（位元組碼）與 `program.mbc.mac`，放在封包目錄**旁邊**，不屬於封包，不列入 `integrity.json`，不匯出 | 執行 VM 的那個行程 |

- **匯出的 `.meowcart` 只含 `program.meow` 和容器標頭**，不含 `cart.json`、`.mdl`、海報或任何衍生物。
- **從外部來的 `.meowcart`，匯入時只取 `program.meow`；容器裡其他任何檔案一律忽略（不讀、不驗、不安裝）**，`cart.json`、海報、`views/`、`shade/`、位元組碼、MAC 全部在本機重新產生。`integrity.json` 只是無簽章的雜湊，不能當成信任來源：如果沿用外來的 `.mdl`，攻擊者可以附上手工的繪圖清單繞過面積、指令、字形預算與安全閘門（`TEXT` 指令可以帶任意 UTF-8），或用假的 `cart.json` 少報能力。模糊測試目標 `fuzz_share` 要涵蓋這個容器。
- `.meowcart` 的容器沿用 `.mptheme` 的二進位框架，換一個 magic（`MPCRT\0\0\x01`）和清單檔名；封包程式碼可以對 `(magic, prefix, manifest 檔名, validate 函式)` 泛化。副檔名白名單要加 `meow` 與 `mdl`。
- `program.mbc.mac` 是用裝置本機金鑰做的 HMAC-SHA256，由**宿主的原生程式碼**驗（iOS 擴充套件本來就用 CryptoKit 驗主題）。VM crate 不帶任何密碼學相依。
- MAC 通過之後，VM 仍然跑**結構驗證器**（§16.3）。位元組碼永遠不被信任，包括 app 自己產生的。
- 使用者匯入的元件要經過 App Group 才能到擴充套件，這需要「完整取用」；沒有的話擴充套件只能跑隨 app 附帶的程式。這是既有匯入主題就有的限制。

### 14.3 匯入管線

```
文字 → 擷取 → 正規化 → 解析 → 檢查（型別/效果/層級/能力/上界/污染）
     → [T1] 展開插槽與產生器 → 舊解析器 → 舊正規化器 → schema 驗證 → 對比規則
     → 安全閘門（字面量、識別字、sprite 調色盤）
     → 烘海報與互動後預覽 → 輸出閘門（文字串接、數字、QR；§7 第 13 步）
     → 匿名化（沿用 anonymize_for_sharing 的單一關卡）
     → [T2] 編譯位元組碼 → 寫 MAC
     → 原子安裝（temp 目錄 rename + fsync，沿用 ugc_package.rs:457-505）
```

每一步都有上限，因為**編譯器本身在處理不可信的分享碼**：

| 步驟 | 上限 |
| --- | --- |
| 產生器展開 | **邊展開邊檢查**區塊數量上限（`MAX_MOTIFS` 8、`MAX_VECTOR_LAYERS` 16、`MAX_RIG_NODES` 12），不是展開完才檢查；總展開行數 ≤ 64 |
| 常數折疊、插槽與產生器、`BakeTheme` 的一次烘焙 | 共用一個 2 000 000 燃料的編譯預算。**這個數字只管 `BakeTheme` 與匯入時的折疊**，不包含下面三列 |
| 對比取樣（§8.4 a） | 獨立的 4 000 000 燃料池且最多 256 次烘焙（含失敗嘗試），達到任一上限即停並報 `W-CON-001`；僅於匯入／發布呼叫 |
| 著色器的 CPU 後備與閃爍取樣 | 各自的預算（§10.5、§16.4a） |
| `BakeViews` 的烘焙 | 每份清單受該宿主的 `view` 預算限制（§17.3）；一次完整烘焙是一個**可續傳的工作佇列**，總量與牆上時間的上限在 §17.4 |
| 成本與區間分析 | 飽和算術、每個函式記憶化一次、每個頂層 `let` 依相依順序記憶化一次 |
| 型別大小 | 飽和算術，在具現化之前檢查（§3.4） |
| did-you-mean | 最多 256 個長度 ≤ 64 字元的候選、編輯距離 ≤ 2（2–5 字元限 1，1 字元不猜，§12.1） |
| 診斷與正規化紀錄 | 錯誤與警告合計最多 10 則（錯誤可頂替警告），`N-NRM` 紀錄另計最多 32 則；省略筆數記於 `Report::dropped`（§3.4、§12.1） |

---

## 15. 決定性

一次執行是 `(正規原始碼, 成本表版本, 宿主設定檔版本, 種子, 實際頻率, 輸入日誌)` 的純函式。輸入日誌是除錯用的格式，只存在於 Studio 本機；**它不進檢舉附件、不進分享碼、不離開裝置**（它記的是使用者按過哪些 pad）。

輸入日誌必須包含程式觀察得到的**每一個**外部值：

| 輸入 | 怎麼記錄 |
| --- | --- |
| 觸控與 pad | 每個 `MPLEvent`，連同它被交給 VM 的 tick |
| 環境 `MPLEnv`：kit 的全部 token（已解析的顏色、`radius`、`stroke`、`font`、`material`、`motif`、`dark`）、`device.scheme`／`reduceMotion`／`lowPower`／`locale`、`box.w`／`box.h` | `start` 時一筆；之後任何一項改變時一筆環境事件（kind 6），在下一個 tick 邊界生效 |
| 牆上時鐘資料：`clock`、`date`、`battery` | `start` 時一筆；值改變時一筆事件（分鐘、日期、5% 的電量階） |
| 暫停與繼續 | 各一筆，連同 tick |

早先的草案只把 `clock`／`date`／`battery` 列為被記錄的輸入，但 `on` 處理器讀得到 `device.lowPower`、`kit.dark`、`kit.accent.r` 這些值，它們在執行中會變；不記錄的話重播會分岔。

| 規則 | 內容 |
| --- | --- |
| 時間 | 只有宿主餵入的整數 tick。VM 不讀任何時鐘。丟棄的積壓不補跑、tick 不跳號（§6.7） |
| 亂數 | PCG32，狀態在 VM 內，種子由宿主給並記入日誌；回滾時一併還原（§6.6） |
| 浮點 | f64 的 `+ - * /`、`sqrt`、比較（IEEE 規定正確捨入）。**不用融合乘加**，不用平台內建的超越函式。 |
| 超越函式 | `sin cos tan asin acos atan atan2 exp log pow` 用 crate 內自帶的純 Rust 實作，演算法與 83 個多項式常數鎖定自 **FreeBSD `msun`（Sun fdlibm）`freebsd/freebsd-src` 提交 `79d5c5beab281b225e29ce6fbc6128de781ba244` 的 `lib/msun/src/`**（歸屬與差異載於 `THIRD_PARTY.md`）。`log` 逐位元對齊 `e_log.c`（已在 native arm64 與 wasm32 以 106 212 組輸入驗證零差異；`log(0)` 為 `−∞` 飽和至 `−1e15`，負數為 NaN 轉 `0`）；`__rem_pio2` 包含至約 `9π/4` 的短化簡分支、`exp` 包含小引數門檻高位字。刻意簡化（仍完全決定性）：未移植大角度 `|x| ≥ 2^20·π/2` 的 Payne–Hanek 化簡（沿用三段 Cody–Waite），`tan` 由單次化簡的 `sin / cos` 計算，`atan2` 由 `atan` 依象限組成，`pow` 由小整數連乘或 `exp(y · log|x|)` 組成。`hash`／`noise`／`noise2`／`ease` 的規範公式見 §11.2 |
| NaN 與轉換 | NaN 正規化成 0；浮點轉整數飽和；結果飽和到 ±1e15；`for i in lo..hi` 的小數範圍以 binary64 遞增 `i += 1.0` 決定次數 |
| 迭代順序 | 沒有 map；陣列與清單是插入順序 |
| `scheme` | 有 `kit.dark` 的宿主於求值當下解析成單一顏色（§5），存進 `state` 後不隨外觀變動；`BakeTheme` 烘焙期則保留為顏色對並對純色函式逐邊套用 |
| GPU | **永遠不決定性**，永遠不回饋到狀態 |

arm64 與 x86_64 之間逐位元相同是**主張，尚未證明**（未驗證）。在承諾「可重播」之前，必須先用黃金狀態雜湊在 iOS arm64、Android arm64／x86_64、macOS 上證明（§18 的測試 5）。

---

## 16. 實作架構（Rust）

### 16.1 Crate

兩個新 crate，都是 `#![forbid(unsafe_code)]`。只有 `meowpuut-ffi` 保留它的 `unsafe` 許可。

| Crate | 連結進 | 相依 | 內容 |
| --- | --- | --- | --- |
| `meowpuut-script` | 主 app、Studio、Android 函式庫、CLI、WASM。**不進 iOS 鍵盤擴充套件。** | **零必要相依**；`meowpuut-skin` 僅為預設關閉的選用 `legacy-differential` feature（差分測試用，程式庫本身不呼叫舊解析器，C7 展開文字由呼叫端交給舊解析器）；VM crate 落地前先自帶 `bound::cost` 與 `fold::math` | 前端全部 |
| `meowpuut-script-vm` | 以上全部，加上 iOS 鍵盤擴充套件（L5 起） | **零相依**；`no_std + alloc`；不拉進 `serde_json`、`png`、任何密碼學 | 驗證器、直譯器、繪圖清單編碼器 |

iOS 鍵盤擴充套件今天刻意不連結 skin crate，這一點維持不變。

**前端公開契約與內部不變量：**

- 所有公開進入點（`check`、`format`、`fold`、`expand`、`compile`）在成功時亦回傳輸出與完整 `Report`（`Output { value, report }`），使警告、`N-NRM` 紀錄與 `dropped` 得以保留，且呼叫端（CLI、WASM、Studio）每次請求只需跑一次管線。靜態分析中繼資料收斂在 `Option<CheckedSummary>`，僅在靜態檢查成功後存在。
- 檢查結果（`Checked::ty()`／`res()`）明確區分「未解析的語法節點（例如無獨立值的呼叫目標）」與真實的 `Unit`／`Res::None`；54 個標準內建函式共用單一窮舉表，同時定義簽名形狀、GPU 資格、燃料費率與折疊分派（宿主呼叫費率只套用於已解析的宿主函式）；敘述迴圈與宣告產生器各自配置獨立的 `LoopId`。
- 將借用式 `Checked<'a>` 重構為擁有式 `Program`（搭配借用視圖）刻意延後至 VM 里程碑（L4a）起點進行。

`meowpuut-script` 的模組：

| 模組 | 內容 |
| --- | --- |
| `lex`、`parse`、`ast` | 三個詞法層、遞迴下降解析器、帶 span 的 AST |
| `norm` | §13 的拼寫正規化 |
| `fmt` | 正規格式化器 |
| `diag` | 診斷結構、渲染、did-you-mean |
| `check` | 名稱、型別、效果、能力、污染、層級推斷 |
| `bound` | 燃料／堆疊／狀態／繪圖指令的靜態上界 |
| `fold` | 常數折疊與烘焙期求值（T1 直譯，共用 VM 的數學） |
| `expand` | 插槽與產生器 → 字面的舊語法文字（C7） |
| `shade` | 可上 GPU 檢查、`LEGACY`／`MSL`／`AGSL` 發射器、舊 C 風格前端 |
| `compile` | AST → 位元組碼、除錯對照表（只留在 app 端） |
| `host` | `HostProfile` 表、`kit_map`、授予矩陣測試 |
| `pkg` | `.meowcart`、`MPT3-` |

`meowpuut-script-vm` 的模組：`code`（格式）、`verify`、`vm`、`cost`、`math`、`rng`、`drawlist`（編碼器、面積計費、幾何夾限、清單驗證）、`flicker`（§16.4a）、`saveblob`。

### 16.2 為什麼是位元組碼 VM，不是走訪 AST

**決定：有型別的暫存器位元組碼 + 無堆疊（stackless）直譯器。**

| 考量 | 走訪 AST | 位元組碼 VM |
| --- | --- | --- |
| 擴充套件要不要帶解析器 | 要（或帶序列化的 AST，等於另一種位元組碼） | 不用；只帶驗證器 + 直譯器 |
| 燃料計量 | 粗（Rhai 自己說是「非常粗略的量測」） | 每個 basic block 精確且可版本化 |
| Rust 原生堆疊 | 深的運算式會遞迴 | 明確的 frame 陣列，深度靜態已知 |
| 驗證不可信輸入 | 要驗整棵樹 | 線性時間的驗證器 |
| 靜態上界對得上執行期嗎 | 難 | 同一張成本表，可以測「實測 ≤ 上界」 |
| 實作量 | 少 | 多（編譯器 + 驗證器） |

烘焙期（T1）的求值在 app 端，可以直接折疊 AST，不需要位元組碼；位元組碼只給 `Live` 宿主和 `BakeViews` 用。

VM 的形狀：

- 32 位元指令；值是不帶標籤的 8 位元組格（型別是靜態的，所以不需要標籤，也不裝箱）。
- `state` 是一個攤平的格陣列；記錄與陣列攤平進去。
- `create` 時一次配置：常數 + 狀態 + 狀態快照 + save + 暫存器堆疊（≤ 2048 格）+ 繪圖清單緩衝區。之後不再配置。
- `step(fuel) -> Done | OutOfFuel`（沿用 piccolo 的 `Executor::step` 設計，不採用該 crate）。
- 宿主呼叫是索引進一張由能力遮罩建立的表。繪圖呼叫往緩衝區附加，滿了回傳錯誤結果，**從不 panic**。
- 自己寫，不採用現成引擎：Rhai 是走訪 AST、計量粗、無法在評估中途暫停；piccolo 自述尚未成熟且含少量 `unsafe`；Wasm 需要另一個編譯器和第二個驗證面。

### 16.3 位元組碼格式 `MBC1` 與驗證器

小端序。

```
magic      "MBC1"
lang       u8 major, u8 minor          // 8, 0
cost       u16                         // 成本表版本，1
host       u16                         // 宿主 id 的索引
caps       u32                         // 宣告的能力（僅供參考）
counts     u16 × 8                     // 常數、型別、函式、進入點、狀態格、save 格、最大暫存器、最大呼叫深度
sections   const_pool | fn_table | entry_table | code | block_fuel
           | ext_table                 // 擴充表（有任一擴充時附加於 block_fuel 之後；否則省略以相容既有模組）：
                                       //   u8 timers(≤8) | u8 assets(≤4) | u16 fx_count(≤64) | u16 save_fields(≤32) | u16 pad(=0)
                                       //   asset_ids[assets]（槽位順序，u8 kind 0 img 1 builtin, u8[32] 像素 id（§9.5）或 NUL 補齊的內建圖名稱, u8[3] pad=0；名稱不合 §9.5 即驗證失敗）
                                       //   fx_table[fx_count]（CANVAS.md §9.2）：每筆以 u8 tag 開頭；
                                       //     tag 0 = Synth：u8 wave(0..4) | u16 pad(=0) | f64 × 11（freq, to, attack, decay, sustain, hold, release, gain, cutoff, vib_depth, vib_rate），共 92 B
                                       //     tag 2 = Synth2（CANVAS-LIMITS G-7）：u8 wave | u8 filter(0..2) | u8 pad(=0) | f64 × 16（前 11 個同 tag 0，再 q, noise, noise_center, noise_q, noise_decay）；只有用到新欄位的音色寫 tag 2
                                       //     tag 1 = HapticPattern：u8 seg_count(1..16) | u16 pad(=0) | seg_count × 20 B（f32 at, u8 kind 0 tap 1 buzz, u8[3] pad=0, f32 strength, f32 sharp, f32 dur）
                                       //   save_schema_hash u8[32]（§16.5a；save_fields == 0 時為 32 個 0）
                                       //   save 記錄（僅當 save_fields > 0，§16.5a）：cart_hash u8[32] | defaults f64[save 格] | domain[save 格]
                                       //     domain：u8 tag = 0 num | 1 bool | 2 color | 3 enum 範圍（u8 min, u8 max）
                                       //             | 4 enum 集合（u8 n(1..32), u8[n] 嚴格遞增）
```

沒有行號表（除錯對照表 `program.map` 只在 app 端）。

驗證器是線性時間的，拒絕任何不符合下列條件的輸入：

1. 標頭、區段長度、計數彼此一致，總長 ≤ 64 KiB，常數池 ≤ 8 KiB。
2. 每個 opcode 合法；每個暫存器、常數、狀態格索引在範圍內。
3. 每個跳躍目標是 block 的開頭；每個 block 都有燃料項。
4. 呼叫圖無環，深度 ≤ 16；每個函式的暫存器數 ≤ 256。
5. 每個宿主呼叫的索引都在**宿主給的**能力遮罩內。
6. `view` 進入點可達的程式碼不含寫狀態的指令，也不含 `acts` 類宿主呼叫。
7. 每一條迴圈回邊的起點 block 都有 ≥ 2 的燃料項（`while` 的 `cond` block 自帶比較 1 + 回邊跳躍 1，§6.3），而且回邊跳躍指令是 `JMP_BACK`（執行前檢查燃料）。`for` 的回邊另帶計數上界指令；`while` 只靠燃料，這就是它的終止證明。著色器發射器不接受任何 `while`。違反時是 `E-MBC-029`。
8. `ext_table`（`E-MBC-028`）：有 `save` 格的模組一定帶 save 記錄；每個宣告初值是有限數且落在自己的 domain 內；`save` 的動態索引走 `GETSVX`／`SETSVX`（`base + len ≤ save 格`，需要 `save` 能力，`view` 可達程式碼不得 `SETSVX`）。計時器槽位、圖片槽位、`fx_table` 索引與 save 欄位的每個參照都在範圍內；`fx_table` 每筆的數值已在合法範圍（`CANVAS.md` §9）；圖片槽位數、計時器槽位數不超過上限。每個 `sfx.synth`／`haptic.pattern` 的 `HOST` 指令，必須在同一 block 內緊接在 `LOADI a, fx_index` 之後（`a` 是它的第一個引數暫存器），且該索引分別指向 `tag 0` 或 `tag 2`（`sfx.synth`、`sfx.synthSeed`）／`tag 1`（`haptic.pattern`）記錄。

### 16.4 繪圖清單 ABI `MDL1`

固定佈局的小端序（little-endian，IEEE-754 `f32`／`f64`）二進位指令流，不是 JSON。座標是 view 邏輯單位（左上原點、`+x` 向右、`+y` 向下、順時針弧度）的 `f32`；顏色是小端序 `u32` 直通 alpha sRGB8 `0xRRGGBBAA`（`R = (c >> 24) & 0xFF`、`G = (c >> 16) & 0xFF`、`B = (c >> 8) & 0xFF`、`A = c & 0xFF`；已依外觀解析）。混合與漸層插值一律在預乘 alpha 的 sRGB 空間進行（`dst' = src_pre + dst_pre * (1 - src_a)`；GPU 重播器綁定非 sRGB 編碼目標如 Metal `.bgra8Unorm`／GLES3 `GL_RGBA8` 以避免重複 gamma）。清單自成一體（文字已經格式化成 UTF-8 內嵌），所以**沒有 VM 的重播器**也能畫；`keyboard.theme`、`keyboard.canvas` 與 `deco.*` 共用同一份 `MDL1` 重播器。

```text
header (16 bytes):  "MDL1" | u16 version = 1 | u16 op_count | u32 byte_len | u16 view_w_q | u16 view_h_q
                    （view_w_q / view_h_q 是 view 的寬高，以 1/8 邏輯單位量化：round(v * 8.0)）
op:                 u8 opcode | u8 flags | u16 size_bytes | payload（含 4 位元組標頭，補 0 至 4 位元組對齊）
```

| opcode | 名稱 | payload |
| --- | --- | --- |
| `0x01` | `CLEAR` | color |
| `0x02` | `RECT` | x y w h, color |
| `0x03` | `RRECT` | x y w h r, color（`flags` bit 2 = 連續超橢圓圓角） |
| `0x04` | `CIRCLE` | cx cy r, color |
| `0x05` | `ELLIPSE` | cx cy rx ry, color |
| `0x06` | `LINE` | x0 y0 x1 y1 width, color |
| `0x07` | `TRI` | x0 y0 x1 y1 x2 y2, color |
| `0x08` | `POLY` | u16 n (≤ 16), u16 reserved, 點…, color |
| `0x09` | `ARC` | cx cy r a0 a1 width, color |
| `0x0A` | `TEXT` | x y size, color, u8 align, u8 weight, u16 len, UTF-8 |
| `0x0B` | `SPRITE` | u16 sprite_id, u16 sprite_flags, cx cy scale rot |
| `0x0C` | `CAT` | u8 who, u8 pose, u16 cat_flags, cx cy size rot |
| `0x0D` | `ICON` | u16 icon_id, u16 icon_flags, cx cy size, color |
| `0x0E` | `SHADE` | u16 shader_id, u16 reserved, x y w h |
| `0x10` | `PUSH` | — |
| `0x11` | `POP` | — |
| `0x12` | `XFORM` | 2×3 仿射矩陣 `a b c d tx ty`（translate／rotate／scale 都編成這個） |
| `0x13` | `ALPHA` | a |
| `0x14` | `CLIP` | x y w h |
| `0x20` | `LIVE_CLOCK` | x y size, color, u8 format, u8 align, u16 weight_baseline |
| `0x21` | `LIVE_TIMER` | x y size, color, f64 until, u8 align, u8 weight, u16 reserved |
| `0x22` | `LIVE_PROGRESS` | x y w h, color, f64 from, f64 until, u32 reserved |
| `0x30` | `A11Y` | u16 len（≤ 192 位元組）, u8 has_value, u8 reserved, i32 value, UTF-8 |
| `0x40` | `GRAD_LINEAR` | x y w h param, x0 y0 x1 y1, u8 shape_kind, u8 stop_count (2–8), u16 stroke_w_q64, stops `(color, f32 t)`… |
| `0x41` | `GRAD_RADIAL` | x y w h param, cx cy rx ry, u8 shape_kind, u8 stop_count (2–6), u16 reserved, stops `(color, f32 t)`… |
| `0x42` | `SILHOUETTE` | x y w h param, color, stroke_width, dash_on, dash_off, u8 shape_kind, u8 stroke_mode, u16 reserved |
| `0x43` | `SHADOW_DROP` | x y w h param, dx dy blur_radius, color, u8 shape_kind, u8 shadow_flags, u16 reserved |
| `0x44` | `MATERIAL_BACKDROP` | x y w h param, fallback_color, u8 material_kind, u8 shape_kind, u8 blur_px, u8 mat_flags |
| `0x45` | `GLYPH_RUN` | size, ink_color, halo_color, u8 atlas_id, u8 font_family, u8 weight, u8 halo_mode, u16 count, u16 run_flags, halo_param, `(u32 cp, f32 x, f32 y)`… |
| `0x46` | `PIXEL_BITS` | x y bit_size, ink_color, halo_color, u8 cols, u8 rows, u8 halo_bits, u8 bit_flags, MSB-first 位元流 |
| `0x47` | `BLEND_MODE` | u8 mode（0 SrcOver、1 Clear、2 PlusLighter、3 DstOut；限 `PUSH`..`POP` 內）, u8[3] reserved |
| `0x48` | `SHADE_RECT` | u16 shader_id, u8 shape_kind, u8 shade_flags, x y w h param, u0 v0 u1 v1, key_color |
| `0x49` | `SHADER_DEF` | u16 shader_id, u8 shader_kind, u8 opacity_u8, accent_color, u16 speed_q8, u16 intensity_q8, u16 scale_q8, u16 code_len, UTF-8 |
| `0x4A` | `PATH_BEZIER` | color, stroke_width, u16 verb_count (≤ 64), u16 point_count (≤ 192), verbs…, `(f32 x, f32 y)`… |
| `0x50` | `ANIM_KEY` | 按鍵狀態與連動彈簧描述子（限 `PUSH`..`POP` 內；欄位與公式見 `HOSTS.md` §5.10） |
| `0x51` | `ANIM_AMBIENT` | 常駐圖層／機關週期動畫描述子（限 `PUSH`..`POP` 內；見 `HOSTS.md` §5.10） |
| `0x52` | `ANIM_TELEMETRY` | 全盤鍵光與空白／換行觸發描述子（見 `HOSTS.md` §5.10） |
| `0x53` | `LAYER_REGION` | u8 region_id, u8 region_flags, u16 reserved, x y w h, u32 content_hash（髒區追蹤標記） |

- `0x02..0x05`、`0x07`、`0x08` 的 `flags`：bit 0 = 外框（尾隨 `f32 outline_width`）、bit 1 = 雙色線性漸層（尾隨 `u32 color_to, f32 angle_rad`；方向 `(cos a, sin a)` 投影於包圍盒，故 `90deg = π/2` 為由上而下）；`0x03 RRECT` 另允許 bit 2 = 連續超橢圓圓角。`0x0A TEXT` 的 `flags`：bits 0–1 為 baseline（0 alphabetic、1 middle、2 top），bits 2–4 為字族（0–4）。其餘未定義位元必須是 0。
- `0x40..0x53` 是 L3a 的通用與鍵盤擴充指令（語法與預算定義在 `HOSTS.md` §3.1 與 §5）：T1 `view`（`deco.*`、`keyboard.theme`）可經 `draw.linearGrad`、`draw.radialGrad`、`draw.silhouette`、`draw.shadow`、`draw.backdrop`、`draw.glyphRun`、`draw.pixelText`、`draw.blend`、`draw.shadeShape`、`draw.bezier`、`draw.ambient` 直接發射對應指令，而 `keyboard.theme` 的宣告區塊（`surface`、`keycap`、`effects`、`layers`、`motifs`、`rigs`）亦透過同一編碼器發射同一份 `MDL1` 清單，讓雙端通用 GPU 重播器（Metal、AGSL／GLES3）同時服務鍵盤、`deco.*` 小工具／動態島與 `keyboard.canvas`。
- 重播器有三個：Swift（iOS：Metal 鍵盤／畫布重播器，小工具可選 Core Graphics）、Kotlin（Android：API 33+ AGSL／RenderNode GPU、API 26–32 GLES 3 GPU）、Rust 軟體光柵（測試參考、海報與小工具點陣圖烘焙）。三者必須用同一批黃金清單比對（容差內）。
- 變換堆疊深度 ≤ 8，裁切堆疊 ≤ 4，每個 view 的文字字形數有上限（§17）。`A11Y` 每份清單最多 1 個、≤ 48 個字形，計入字形預算與指令數。

**幾何夾限（編碼器，在計費之前）。** 不論程式傳什麼值：

| 參數 | 夾到 |
| --- | --- |
| 所有座標 | ±4 × max(view 寬, view 高) |
| `LINE`／`ARC` 的 `width`、外框寬度 | 0.25–32 |
| `TEXT`／`GLYPH_RUN`／`LIVE_CLOCK`／`LIVE_TIMER` 的 `size` | 4–96（腳本 `draw.text` 為 6–96，`keyboard.canvas` 是 8–40） |
| `ICON`、`CAT` 的 `size`；`SPRITE` 乘上 `scale` 之後的邊長 | ≤ view 短邊 × 2 |
| `XFORM` 的縮放係數 | 1/64–64（矩陣的每個元素另夾在 ±1e4） |
| `ALPHA` | 0–1 |
| `POLY` 的點數 | ≤ 16 |

**面積計費（編碼器）。對所有會出像素的指令生效。** 單位：1 面積單位 = view 面積的 1/64；帳本以 1/16 單位累加（`u32` 飽和）。

| 類別 | 指令 | 怎麼算 |
| --- | --- | --- |
| 填色類 | `CLEAR RECT RRECT CIRCLE ELLIPSE TRI POLY SPRITE CAT SHADE GRAD_LINEAR GRAD_RADIAL SILHOUETTE SHADOW_DROP MATERIAL_BACKDROP PIXEL_BITS SHADE_RECT PATH_BEZIER` | 套用變換與裁切之後的**包圍盒**面積，向上取到整數單位，最少 1 單位 |
| 線條類 | `LINE`、`ARC` | （長度 + 寬度）× 寬度（`ARC` 的長度是弧長），套用變換的縮放，向上取到 1/16 單位，最少 1/16 |
| 字形類 | `TEXT`、`GLYPH_RUN`、`LIVE_CLOCK`、`LIVE_TIMER` | 字形數 × 0.6 × `size` × 1.2 × `size`；`LIVE_*` 以 8 個字形計。向上取到 1/16 單位，最少 1/16 |
| 字形類 | `ICON`、`LIVE_PROGRESS` | `size`²；`w × h`。同上 |
| 不計費 | `PUSH POP XFORM ALPHA CLIP A11Y BLEND_MODE SHADER_DEF ANIM_KEY ANIM_AMBIENT ANIM_TELEMETRY LAYER_REGION` | 0 |

超過 view 的面積預算（§17.3）就丟棄**該指令**並記 `R-AREA`，之後每個放不下的指令同樣丟棄。**燃料和指令數都管不到宿主重播的成本**，這是補上那個洞的方法：512 個旋轉的全畫面半透明漸層會在第 6 個之後全部被丟掉；384 條寬 160 的全畫面線先被夾成寬 32，每條約 13 單位，第 30 條之後被丟掉；384 個尺寸 4000 的圖示先被夾到短邊的 2 倍，每個是 4 倍畫面（256 單位），第 2 個就被丟掉。早先的草案只對填色類計費，線、弧、文字、圖示是 0，面積預算可以被完全繞過。

**重播器的驗證規則（規範；Swift、Kotlin、Rust 三個重播器都要做）。** 重播器讀的是 App Group 或安裝目錄裡的檔案，必須把它當成不可信輸入。開始畫之前先走訪整份清單一遍：

1. 標頭的 magic 與版本正確；`byte_len` 等於檔案長度，且 ≤ 該宿主的清單上限（`HOSTS.md` §2.5、`keyboard.theme` 為 1 MiB）；`op_count` ≤ 該宿主的繪圖指令預算（`keyboard.theme` 含字景上限 65 535）。
2. 每個指令：`size_bytes` ≥ 4、是 4 的倍數、游標加上它不超過 `byte_len`。**游標必須嚴格前進**（所以 `size_bytes = 0` 的指令不會讓跳過迴圈原地不動）。
3. 已知的 opcode：`size_bytes` 等於下表的固定長度，或落在可變長度的範圍內；`POLY` 的 n ≤ 16；`GRAD_LINEAR` stop 2–8、`GRAD_RADIAL` stop 2–6；`GLYPH_RUN` count 1–4096；`PIXEL_BITS` 邊長 1–64；`PATH_BEZIER` verb 1–64、point ≤ 192；`SHADER_DEF` `code_len` ≤ 8192 且為合法 UTF-8；`TEXT`／`A11Y` 的 `len` 與 `size_bytes` 一致，且內容是合法的 UTF-8；`flags` 沒有未定義的位元。
4. 未知的 opcode（不在標頭宣告版本的 opcode 表內）：**整份拒絕**，不跳過（[MDL1.md](MDL1.md) §3.5；Core 回 `UnknownOpcode`，`-26`）。舊重播器不會畫出缺了新指令的半套畫面。
5. 走訪到的指令數等於 `op_count`；結束時游標等於 `byte_len`。
6. `PUSH`／`POP` 成對，深度 ≤ 8；`XFORM`、`ALPHA`、`CLIP`、`BLEND_MODE`、`ANIM_KEY`、`ANIM_AMBIENT` 只能出現在 `PUSH` 與 `POP` 之間；`CLIP` 的巢狀 ≤ 4；`A11Y` ≤ 1 個。
7. 任何一條不成立：**整份清單丟棄**，改畫海報或宿主的預設佔位，不做部分重播。

| opcode | payload 長度（位元組，不含 4 位元組的指令標頭） |
| --- | --- |
| `CLEAR` | 4 |
| `RECT`／`RRECT`／`CIRCLE`／`ELLIPSE`／`TRI` | 20／24／16／20／28；有外框旗標 +4，有漸層旗標 +8 |
| `LINE`／`ARC` | 24／28 |
| `POLY` | 4 + 8n + 4（n ≤ 16）；旗標同上 |
| `TEXT` | 20 + len，補到 4 的倍數 |
| `SPRITE`／`CAT`／`ICON`／`SHADE` | 20／20／20／20 |
| `PUSH`／`POP` | 0 |
| `XFORM`／`ALPHA`／`CLIP`／`BLEND_MODE` | 24／4／16／4 |
| `LIVE_CLOCK`／`LIVE_TIMER`／`LIVE_PROGRESS` | 20／28／36 |
| `A11Y` | 8 + len，補到 4 的倍數 |
| `GRAD_LINEAR`／`GRAD_RADIAL` | 40 + 8 × stop_count |
| `SILHOUETTE`／`SHADOW_DROP`／`MATERIAL_BACKDROP` | 40／40／28 |
| `GLYPH_RUN` | 24 + 12 × count |
| `PIXEL_BITS` | 24 + ceil(cols × rows / 8)，補到 4 的倍數 |
| `SHADE_RECT`／`SHADER_DEF` | 44；16 + code_len（補到 4 的倍數） |
| `PATH_BEZIER` | 12 + align4(verb_count) + 8 × point_count |
| `ANIM_KEY`／`ANIM_AMBIENT`／`ANIM_TELEMETRY`／`LAYER_REGION` | 68／28／24／24 |

（長度是照欄位寬度算的：座標 `f32`、顏色 `u32`、`f64` 佔 8。實作時以 Rust 編碼器的常數表為準，三個重播器從同一張表產生。）

Rust 的 `fuzz_drawlist` 語料要匯出成 Swift 與 Kotlin 重播器的單元測試（§18 測試 19），因為那兩個重播器不在 Rust 模糊測試的範圍內。

### 16.4b 擴充指令與 `MDL1` 第 2 版

`MDL1` 第 1 版已用掉 `0x40`–`0x53`（漸層、輪廓、陰影、材質、字形串、`BLEND_MODE 0x47`、`PATH_BEZIER 0x4A`、動畫描述等，規範在 `MDL1.md` §3.4）。第 2 版的新指令填進同一個編號空間的空位，不另開格式：

- 清單含下表任何指令，或 `BLEND_MODE` 的 `mode ≥ 4`，標頭 `version` 必須寫 `2`；不含時維持 `1`（舊清單逐位元組不變）。第 3、4 版（`keyboard.theme` 專用的 `0x55`–`0x5E` 與既有指令的擴充）規範在 [MDL1.md](MDL1.md) §3.5–§3.9。只懂第 1 版的重播器依驗證規則第 1 條**整份拒絕**第 2 版清單、改畫海報；不會用「跳過未知指令」畫出缺了路徑或圖片的半成品。
- 所有欄位小端序、4 位元組對齊；夾限在**編碼器**做，重播器再驗一次範圍，超出即整份丟棄（驗證規則第 7 條）。

| opcode | 名稱 | `size_bytes` | payload（自 `+4` 起） |
| --- | --- | --- | --- |
| `0x47` | `BLEND_MODE`（擴充） | `8` | `u8 mode (0..15)`、`u8 pad[3]`（必須為 0，限 `PUSH`..`POP` 內；`MBC1` `DRAW` arity = 1，`c = 0`）；編號與公式見 `CANVAS.md` §8.6 |
| `0x4B` | `PATH_EX` | `32 + align4(v) + 8p [+8]` | `u32 color`、`f32 stroke_w (0 = 填色)`、`u8 fill_rule (0 nonzero, 1 evenodd)`、`u8 cap (0 butt, 1 round, 2 square)`、`u8 join (0 miter, 1 round, 2 bevel)`、`u8 dashed (0/1)`、`f32 miter_limit (1..10)`、`f32 dash_on, dash_off`、`u16 verb_count (1..1024)`、`u16 point_count (≤ 3072)`、`u8 verbs[align4(v)] (0 M, 1 L, 2 Q, 3 C, 4 Z)`、`p × (f32 x, y)`；`flags` bit 1 = 二色線性漸層，尾端再帶 `u32 color_to, f32 angle` |
| `0x4C` | `TEXT_BOX` | `44 + align4(2·n) + 12·s + align4(len)` | `f32 x, y, w, h, size, line_h`、`u32 color`、`u8 align (0 L, 1 C, 2 R, 3 justify)`、`u8 valign (0 top, 1 mid, 2 bottom)`、`u8 weight`、`u8 family`、`u8 line_n (1..32)`、`u8 overflow (0 clip, 1 ellipsis)`、`u8 span_n (0..8)`、`u8 pad`、`u16 len (≤ 1024)`、`u16 pad`、`u16 line_start[line_n]`（位元組偏移，編碼器排版好的換行點）、`span_n × (u16 start, u16 end, u32 color, u8 weight, u8 style (bit0 italic, bit1 underline, bit2 strike), u16 pad)`、`u8 utf8[len]` |
| `0x4D` | `IMAGE` | `48` | `u16 slot (0..3；MDL1 v3 為 0..19)`、`u8 fit (0 fill, 1 contain, 2 cover)`、`u8 sampling (0 linear, 1 nearest)`、`f32 x, y, w, h`、`f32 u0, v0, u1, v1`、`f32 alpha, radius` |
| `0x4E` | `IMAGE_DEF` | `44` | `u16 slot`、`u16 w_px, h_px`、`u16 pad`、`u8 sha256[32]`；每個用到的槽位在第一個 `IMAGE` 之前出現恰好一次 |
| `0x4F` | `PARTICLES` | `20 + 16·n` | `u8 shape (0 circle, 1 square, 2 sprite, 3 image)`、`u8 blend (0..15)`、`u16 count (1..512)`、`u16 ref (sprite_id 或圖片槽位)`、`u16 pad`、`u32 color0, color1`、`n × (f32 x, y, size, t)`；每顆顏色 = `mix_srgb(color0, color1, clamp(t, 0, 1))` |

規範要點：

1. **路徑**：重播器在 GPU 上鑲嵌（tessellate），曲線平坦化容差 0.25 物理像素；`verbs` 消耗的點數（M、L 各 1，Q 2，C 3，Z 0）合計必須等於 `point_count`，第一個動詞必須是 `M`，否則整份丟棄。KDL 的 `PATH_BEZIER 0x4A`（≤ 64 動詞）保留給內建皮膚；`draw.path` 一律編成 `PATH_EX`。
2. **文字排版是決定性的**：`TEXT_BOX` 的換行點由 Rust 編碼器用與 `draw.textMetrics` 相同的寬度表（`mkd_text_width` 的決定性前進寬度）算好寫入 `line_start`，重播器**不重新排版**，所以 VM 量到的行數、高度與畫面一致。換行規則見 `CANVAS.md` §8.10。
3. **圖片**：重播器依 `IMAGE_DEF.sha256` 從本機內容定址儲存取紋理；找不到或尺寸不符時畫中性灰底佔位（§9.5），不中止整份清單。
4. **粒子**：一個 `PARTICLES` 指令在 GPU 上一次實例化繪製（Metal instanced draw／Android `RenderNode` + AGSL 或 GLES 3 instancing／WebGPU instancing），計 1 個繪圖指令。指令的 `blend` 是它實際使用的混合模式（編碼器把「沿用範圍」解析成明確值），重播器不再看外層 `BLEND_MODE`；`ref` 在 `circle`／`square` 必須為 0、`sprite` < 16、`image` < 4（MDL1 v3 為 < 20）；`flags` 與 `pad` 必須為 0；`x, y` 在 ±4 × view 長邊內、`t` 在 0–1，任一欄位越界整份丟棄。幾何套用目前的變換與裁切。顏色混合是 sRGB 位元組逐通道線性內插後四捨五入（與 `ANIM_KEY` 的 `mix_srgb` 相同）。閃爍限制器逐顆以覆蓋率合成，需要時夾兩端顏色。
   `MBC1` 以 `DRAWPX 0x61`（`a` = 暫存器起點、`b = 0x4F`、`c = 0`，延伸字 `池的 state 格 | 容量 << 16`；暫存器依序 `shape, ref, color(4), to(4), blend`，`blend < 0` 沿用範圍）發出；驗證器要求 `draw` 與 `particles` 能力、容量 ≤ 宿主粒子上限、池整段落在 `state` 內，且只有 `view` 可達。固定燃料 8，執行時另按目前顆數每顆事前加收 2。
   `particles.emit`／`step` 是 `PEMIT 0x62`／`PSTEP 0x63`（`b = c = 0`，延伸字同 `DRAWPX`）。`PEMIT` 讀 `r[a..a+11)` = `n, x, y, speed(2), angle(2), life(2), size(2)`；`PSTEP` 讀 `r[a..a+3)` = `gravity(2), drag`。固定燃料 8，執行時在改動池之前另收：`PEMIT` 每顆實際新增的粒子 12，`PSTEP` 每顆目前存活的粒子 10；不足即 `R-FUEL`，狀態與亂數回滾。驗證器要求 `particles` 能力、不得由 `view` 可達；三種粒子指令合起來至多指到 2 個不同的池，池彼此不重疊、整段落在 `state` 內、容量 ≥ 1 且合計 ≤ 宿主粒子上限。容量 0 的池只求值引數，不發出指令。
5. **面積計費**（接 §16.4 的表）：`PATH_EX`、`TEXT_BOX`、`IMAGE` 以套用變換與裁切後的包圍盒計；`PARTICLES` 以每顆 `size²` 的總和乘上目前變換線性尺度的平方計（向上取到 1/16 單位，混合倍率看指令自己的 `blend`）；在 `mode ≥ 4` 的混合模式範圍內，所有出像素指令面積 ×2（需要讀目的地像素，與 `CANVAS.md` §8.8 一致）。
6. **幾何夾限**：`stroke_w` 0.25–32；`dash_on`、`dash_off` 0.5–256；`size` 同 `TEXT`；`line_h` 為 `size` 的 0.8–3 倍；`radius` 0 到 `min(w, h)/2`；粒子 `size` 0.5 到 view 短邊的 1/4。

### 16.4a 閃爍限制器

§8.6 第 7 點的實作。全部在 Rust（`meowpuut-script-vm::flicker`），所以每個 Live 宿主用的是同一套，包括用硬體 canvas 直接重播的 Android 桌布。

1. 把 view 分成 8 × 4 = 32 格。每一格畫面，編碼器在產生清單的同時，用一個只算「相對亮度」與「是否飽和紅」（R ÷ (R + G + B) ≥ 0.8）的極低解析度光柵（96 × 48）重播同一份清單，得到每格的平均值。文字、貓、圖示、sprite 以包圍盒的平均色近似；`SHADE` 用它貼圖的平均色。
2. 一格的「轉換」：和上一張**實際顯示**的畫面相比，相對亮度變化 ≥ 0.1 而且兩者中較暗的 < 0.8；或者飽和紅的狀態改變。
3. 一格的「閃爍」是一對方向相反的轉換。在任何 1 秒的滑動視窗裡，如果**有 8 格以上（≥ 25% 的畫面）各自超過 3 次閃爍**，限制器就不交出新畫面，宿主繼續顯示上一張，直到條件不再成立。
4. 這是逐格計算的，所以「左半白右半黑、下一格相反」的反相棋盤（全畫面平均亮度不變）一樣會被擋下。
5. 這個光柵不計入燃料；它的成本上界是 96 × 48 × 指令數，要在實機量（未驗證）。

**著色器**不經過繪圖清單，所以在匯入時取樣：用 CPU 後備在 24 × 16 的解析度、`time` 從 0 到 2 秒每 1/15 秒取一張（30 張），污染輸入用一組合成值（t = 0 與 t = 1 各點擊一次、`wpm` = `combo` = `energy` = 1），套用同一條規則；不過是 `E-SHD-010`。取樣的燃料上限是 30 × 384 × 2 000 = 23 040 000，獨立預算，只在主 app 做。**限制：** 取樣只看得到 7.5 Hz 以下的閃爍和這一組輸入；走原文貼入後備的舊著色器（解析不了，C4）無法取樣，只受提示模板的文字約束。這兩點是殘餘風險。

### 16.5 FFI 進入點

依照 `mp_desk_*`／`mp_glyph_strip_*` 的形狀（`meowpuut.h:506-547, 1066-1072`）：結構帶 `struct_size` 做版本控制、呼叫端擁有記憶體、把手可為 NULL、`catch_unwind` 包住。前綴 `mpl_`（已確認 `meowpuut.h` 目前沒有這個前綴）。

```c
/* ---- app 端：cargo feature "script"（不進 iOS 鍵盤擴充套件） ---- */
int32_t mpl_check   (const uint8_t *src, size_t len, uint32_t host,
                     uint8_t *diag, size_t diag_cap, size_t *diag_len);
int32_t mpl_format  (const uint8_t *src, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int32_t mpl_bake_theme(const uint8_t *src, size_t len, const MPLParams *params,
                     uint8_t *theme_json, size_t cap, size_t *out_len,
                     uint8_t *diag, size_t diag_cap, size_t *diag_len);
int32_t mpl_compile (const uint8_t *src, size_t len, uint32_t host,
                     uint8_t *mbc, size_t cap, size_t *out_len,
                     uint8_t *diag, size_t diag_cap, size_t *diag_len);
int32_t mpl_shader_emit(const uint8_t *src, size_t len, uint32_t binding,
                     uint32_t target /* 0 LEGACY, 1 MSL, 2 AGSL */,
                     uint8_t *out, size_t cap, size_t *out_len);
int32_t mpl_share_encode(const uint8_t *src, size_t len, uint8_t *out, size_t cap, size_t *out_len);
int32_t mpl_share_decode(const uint8_t *code, size_t len, uint8_t *src, size_t cap, size_t *out_len);
int32_t mpl_prompt  (uint32_t host, const uint8_t *kit_json, size_t kit_len,
                     uint8_t *out, size_t cap, size_t *out_len);

/* ---- 執行端：cargo feature "script-vm"（零相依） ---- */
typedef struct { uint32_t struct_size; uint32_t fuel_start, fuel_tick, fuel_event, fuel_view;
                 uint32_t draw_ops, area_units, glyphs; } MPLLimits;
typedef struct { uint32_t struct_size;
                 uint8_t kind;        /* 0 press 1 release 2 touch 3 action 4 clock 5 battery 6 env */
                 uint8_t phase;       /* touch：0 down 1 move 2 up 3 cancel */
                 uint8_t touch_id;    /* 0–3；同一根手指從 down 到 up 不變 */
                 uint8_t reserved;    /* 必須是 0 */
                 uint16_t pad_index;  /* 位置索引，絕不是按鍵身分；沒有時是 0xFFFF */
                 int16_t x_q, y_q;    /* 量化到 4 個 view 單位（keyboard.canvas：1） */
                 uint32_t value;      /* release：按住的 tick 數；clock：一天中的分鐘；battery：0–20；其餘 0 */
               } MPLEvent;
typedef struct { uint32_t struct_size; uint8_t status; /* 0 ok 1 out_of_fuel 2 paused */
                 uint8_t busy; uint8_t sfx_n, haptic_n; uint32_t fuel_used;
                 uint32_t sfx[8]; uint8_t haptic[8]; uint32_t wake_at_tick; } MPLStepOut;
/* MPLEnv 另帶 motion：int8_t gravity_q[3]（1/16 g，−16..16）、uint8_t motion_on（使用者未開啟時 0，向量全 0） */

MPLVm  *mpl_vm_create(const uint8_t *mbc, size_t len, uint32_t host, uint32_t caps_mask,
                      uint64_t seed, const MPLLimits *limits, const MPLEnv *env, int32_t *err);
int32_t mpl_vm_step  (MPLVm *, uint32_t ticks, const MPLEnv *env,
                      const MPLEvent *events, size_t n, MPLStepOut *out);
int32_t mpl_vm_view  (MPLVm *, uint32_t view_id, const MPLEnv *env,
                      uint8_t *mdl, size_t cap, size_t *out_len);
int32_t mpl_vm_save  (MPLVm *, const uint8_t key[32], uint8_t *out, size_t cap, size_t *out_len); /* MSB1，≤ 2 160 位元組，§16.5a */
int32_t mpl_vm_load  (MPLVm *, const uint8_t key[32], const uint8_t *in, size_t len);           /* 驗證失敗回傳 E-SAV-002，狀態維持初值 */
int32_t mpl_fx_pcm   (const uint8_t *mbc, size_t len, uint32_t fx_index, int32_t semitone,
                      int16_t *out, size_t cap_samples, size_t *out_samples);               /* sfx.synth 的決定性 PCM，CANVAS.md §9.2 */
void    mpl_vm_free  (MPLVm *);
```

- `MPLEvent` 沒有任何可以攜帶按鍵身分、標籤或文字的欄位。`kind = 6`（env）表示宿主這次傳入的 `MPLEnv` 和上一次不同（kit、外觀、`device.*`、日期）；`date` 與 `session` 的值在 `MPLEnv` 裡，不另設事件種類。
- `MPLStepOut.sfx[]` 的 32 位元編碼與 `haptic[]` 的 8 位元編碼定義在 `CANVAS.md` §9.2。`busy` 在 8.0 保留、必須是 0；`wake_at_tick` 的語意在 §6.7（計時器）。
- `MPLEnv` 帶 kit 顏色（已解析）、外觀、`device.*`、view 的大小、`motion` 量化向量（`CANVAS.md` §7.5），以及烘焙宿主的資料快照。它**不含**任何打字訊號。
- `caps_mask` 與 `limits` 來自宿主，不來自位元組碼。
- **堆疊契約**：前端的 FFI 與 WASM 包裝**不要求宿主提供特定最低執行緒堆疊大小**；所有遞迴走訪受 §3.4 的明確深度預算（含 `EVAL_DEPTH` = 160）約束，Release 建置可在 256 KiB 執行緒堆疊內安全完成，超限一律回傳 `E-LIM-003` 診斷，永不中止。
- Android 需要在 `meowpuut_jni.c` 加對應的 JNI 包裝（目前 74 個匯出）。

### 16.5a 結構化存檔 `MSB1`

`save { }` 的磁碟格式。全部小端序；欄位依 `save` 區塊的宣告順序攤平，每格一個 `f64`。

```
offset  type        field
0       u8[4]       magic "MSB1"
4       u16         version = 1
6       u16         cells (1..256)
8       u8[32]      schema_hash   // SHA-256(正規化的 save 型別簽名：欄位名、型別、順序)，同 MBC1 ext_table
40      u8[32]      cart_hash     // 喵罐內容雜湊（CANVAS.md §10）
72      f64[cells]  payload       // num 原值；bool 0/1；列舉為成員索引；color 為 4 格 0..1；記錄與陣列攤平
72+8c   u8[32]      mac           // HMAC-SHA256(key, 前面全部位元組)
```

- **列舉格**存的是 VM 內的列舉序號（宿主列舉用其固定序號，使用者列舉從 1 起），所以可能不連續；合法集合就是 `MBC1` 的 domain。`cart_hash` = SHA-256(`"meow-content-v1\0"` ‖ 正規原始碼)。`schema_hash`、`cart_hash`、宣告初值與 domain 都由編譯器寫進 `MBC1` `ext_table`，VM 不重新推導。
- **上限**：≤ 32 個欄位、攤平 ≤ 256 格（payload ≤ 2 KiB，整檔 ≤ 2 160 位元組）；超過或欄位含 `text`／`image`／`list` 是 `E-SAV-001`（編譯期）。
- **金鑰**：每個安裝、每個行程容器一把 32 位元組隨機金鑰，存在 iOS Keychain（`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`）／Android Keystore 包裝的 app 私有檔／瀏覽器 `crypto.subtle` 不可匯出金鑰（`web.playground`）。金鑰永不離開裝置、不進分享封包，所以存檔無法在裝置之間搬移或偽造後匯入。
- **載入驗證（邊界，只做一次）**：magic、version、`cells` 與目前程式的 schema 一致、`schema_hash` 與 `cart_hash` 相符、MAC 相符、每格是有限數且在型別值域內（列舉索引在範圍、`bool` 是 0／1、`color` 在 0..1）。任一項不符：`mpl_vm_load` 回傳 `E-SAV-002`，VM 維持 `save` 的宣告初值，宿主橫條顯示「存檔已重置」，並刪除該檔。這是意圖中的領域行為（壞檔不載入），不是靜默後備。
- **寫入**：沿用 `CANVAS.md` §10 的交易語意與寫盤時機；寫檔用「寫暫存檔 → fsync → 原子改名」。
- `MSB1` 不進分享碼、`.meowcart`、海報與檢舉附件；移除喵罐時一起刪除。

### 16.6 沿用 `meowpuut-skin` 的對照

| 既有 | 怎麼用 |
| --- | --- |
| `ugc_dsl.rs` 的區塊與逐行解析器 | **原封不動**；`expand` 的輸出餵給它（C7）。`format_canonical_theme` 加一個 8.0 的列印器。 |
| `ugc_normalize.rs` | 宣告層的寬鬆處理照舊；`vec*` → `float*` 的改寫沿用在舊著色器區塊 |
| `ugc_schema.rs` | 展開後的驗證器；封閉範圍與列舉表也是插槽值的檢查表；數量上限在展開途中套用 |
| `ugc_safety.rs` | 離線閘門擴充到字面量、識別字、sprite 調色盤，加上品牌／遊戲名清單；提示模板機制改成依宿主、由表格產生（目前模板是手抄的，會和驗證器漂移） |
| `ugc_package.rs` | 容器框架、原子安裝、`verify_dir`、`anonymize_for_sharing`；對 `(magic, prefix, manifest, validate)` 泛化以支援 `.meowcart` |
| `names.rs` | 識別字與副檔名規則（加 `meow`、`mdl`） |
| `meowpuut-glyph` 的光柵想法 | Rust 軟體重播器 |

### 16.7 原生端的工作（摘要）

- iOS：`MeowCanvasLayer`，`GlyphBackdrop` 的兄弟。一個序列佇列跑 VM tick + Core Graphics 重播，只有完成的影像回到主執行緒。畫布模式下隱藏鍵盤格，把 `KeyboardKeysView` 的觸控轉給 pad。主執行緒上不跑 VM，每鍵 8 ms 的預算不受影響。
- Android：一個重播用的子 View，VM 在 `HandlerThread` 上（`GlyphController` 的模式），`WallpaperService` 引擎重用它。
- 小工具與動態島：Swift／Kotlin 的清單重播器，沒有 VM。

---

## 17. 預算表

**全部是起始值，沒有實測（未驗證）。** 在提示模板裡公布任何數字之前，必須先在實機上量。每一則上限類錯誤都印出量測值與預算。

### 17.1 成本表 `cost 1`

**這張表必須是窮舉的**：每一個 VM 指令類別和每一個內建函式都有一列；54 個標準內建函式在實作中以單一窮舉表同時驅動型別檢查、GPU 資格、靜態／執行期計費與折疊分派。§18 測試 13 檢查「表列的名字集合 = 實作的內建函式集合」。資料相依的項目在動手**之前**按大小加收。

| 項目 | 燃料 |
| --- | --- |
| 移動、載入常數、純量算術、比較、分支、跳躍、回邊、`return` | 1 |
| 向量算術、向量建構、swizzle | 每分量 1 |
| 讀寫 `state`／`save`／區域的記錄或陣列（整體賦值、整體比較、傳參數） | 每格 1 |
| 陣列／清單索引（含界限檢查） | 2 |
| 讀快照值（`kit.*`、`device.*`、`time.tick`／`dt`／`t`／`rate`、`box.*`、`clock.*`、`date.*`、`battery.*`、`session.*`、事件參數的欄位、`pad.count`、`pad.rows`、`pad.anyDown`、`touch.count`） | 每格 1 |
| 使用者函式呼叫 | 4 + 引數格數 |
| `abs sign floor ceil round fract min max clamp mix step mod`、`len`、`rgb rgba alpha` | 每分量 1 |
| `sqrt smoothstep remap wrap`、`length distance dot normalize cross` | 每分量 2 |
| `sin cos tan asin acos atan atan2 exp log pow`、`hash`、`noise`、`ease`、`lerpAngle`、`shade`、`hsl`、`scheme` | 4（向量版每分量 4） |
| `noise2`、`contrast`、`hitBox`、`hitCircle` | 8 |
| `ensureContrast` | 40（固定 8 次二分） |
| `fmt` | 8 + 每個佔位符 2 |
| 非繪圖的宿主呼叫：`rand.*`、`time.every`、`pad.cols`／`rect`／`center`／`row`／`col`／`index`／`at`／`down`／`held`、`touch.down`／`pos`、`sfx.play`、`sfx.note`、`haptic.tap`、`clock.at` | 8 |
| `draw.*`（每個呼叫，包括 `push`／`pop`／變換／`a11y`） | 8，外加：多邊形每點 2、文字與 `a11y` 每字形 2 |
| `draw.textWidth` | 8 + 每字形 2 |
| `for x in 清單／陣列` | 每次迭代 2（取別名） |
| `xs.push(v)` | 2 + 元素格數 |
| `xs.removeAt(i)` | 2 + 被搬移的格數（後面的元素數 × 元素格數） |
| `xs.remove(x)` | 2；迴圈結束壓實時，每個存活元素加收元素格數 |
| `xs.clear()` | 1 |
| 進入任何 `on` 處理器的基本費（交易快照） | 狀態格數 ÷ 8，向上取整（1 024 格是 128）；粒子池與 8 個計時器槽位（16 格）也算在狀態格數裡 |
| `while` 每圈 | 2（條件比較 1 + 回邊 1），外加本體指令 |
| `draw.path` | 8 + 每個 `path.*` 動詞 2 + 每個點 2（`move`／`line` 1 點、`quad` 2 點、`cubic` 3 點、`close` 0 點） |
| `draw.blend` | 8 |
| `draw.textBox` | 8 + 每字形 3（含決定性換行） |
| `draw.textMetrics` | 8 + 每字形 2 |
| `draw.image`、`draw.particles` | 8；`draw.particles` 另加每顆 2 |
| `asset.width`／`height`、`timer.active`／`remaining` | 2 |
| `particles.emit` | 8 + 每顆新粒子 12（含亂數） |
| `particles.step` | 8 + 每顆目前存活的粒子 10（進入前按清單長度事前加收） |
| `spring` | 6 |
| `spring2`、`integrate`、`bounce` | 12 |
| `collideCircle`、`collideBox` | 16 |
| `sfx.synth`、`haptic.pattern`、`timer.after`／`every`／`cancel`／`clear` | 8 |
| 讀 `motion.*`、`touch.pinch`／`rotate`／`swipe`／`delta()` | 每格 1 |

閃爍限制器的亮度光柵、宿主的重播、聲音合成都**不在**燃料裡；它們各有自己的上限（§16.4a、面積預算、`CANVAS.md` §9.3）。

### 17.2 全域上限

| 項目 | 值 | 理由 |
| --- | --- | --- |
| 原始碼（8.0） | 32 KiB（T0 檔案 64 KiB） | 分享碼 44 KiB 裝得下；§3.4 |
| token | 6000，所有宿主 | §3.4 |
| 型別 | 巢狀 ≤ 4；任何值 ≤ 1024 格 | §3.4 |
| 位元組碼 | 64 KiB | `CANVAS-LIMITS.md` G-2：寬 sprite 表最多約 18 KiB |
| 常數池 | 8 KiB | |
| 函式 | 64；呼叫深度 16；烘焙期合併深度 `EVAL_DEPTH` 160（`E-LIM-003`）；每函式暫存器 256；堆疊共 2048 格 | 靜態可算；整條前端管線可裝入 256 KiB 原生堆疊 |
| `params` | 12 | Studio 一頁放得下 |
| struct 欄位 | 16；陣列與清單容量 256 | |
| sprite | 16 個，各 ≤ 16×16，7 色 | 約 4 KiB |
| `draw.shade` 的目標函式 | 每個喵罐 ≤ 4 個 | §10.5 |
| 數字輸出 | 每個佔位符 ≤ 6 位；每個 view 的數字字形 ≤ 32 | §7 第 13 步 |
| `a11y` | 每個 view 1 次，≤ 48 個字形 | 計入字形預算 |
| 字串字面量 | ≤ 24 字元；文字字面量 ≤ 16 個 | 可逐一過閘門 |
| 單一迴圈 | 4096 次 | |
| 著色器 | 每像素 ≤ 64 次迭代、≤ 2 000 燃料；`LEGACY` 輸出 ≤ 4096 位元組 | §10.1；既有限制 |
| 變換堆疊／裁切堆疊 | 8／4（混合模式隨變換堆疊保存） | |
| VM 實體記憶體 | ≤ 256 KiB | 狀態 1024 格 = 8 KiB（加快照 16 KiB）+ 粒子池 512 × 7 格 = 28 KiB（加快照 56 KiB）+ 堆疊 16 KiB + 清單緩衝 ≈ 24 KiB + 位元組碼 ≤ 64 KiB ≈ 204 KiB。圖片紋理與合成音 PCM 不在 VM 內，各自算在 `image_bytes` 與 `CANVAS.md` §16.2 |
| 鍵盤裡同時存在的 VM | 1 | |
| `while` | 沒有次數上限；終止由燃料保證（每圈 ≥ 2） | §6.3 |
| 計時器 | 每程式 8 個 `TimerTag`；`seconds` 夾在 `[time.dt, 3600]` | §6.7 |
| 路徑 | 每個 `draw.path` ≤ 1 024 動詞、≤ 3 072 點；每個 view 的路徑點合計 ≤ 4 096 | `MDL1` `PATH_EX` |
| 混合模式 | 16 種（`CANVAS.md` §8.6）；`mode ≥ 4` 面積 ×2 | §16.4b |
| 多行文字 | 每個 `draw.textBox` ≤ 1 024 UTF-8 位元組、≤ 32 行、≤ 8 個樣式區段；字形計入宿主字形預算 | `CANVAS.md` §8.10 |
| 圖片 | 每程式 ≤ 4 張；長邊 ≤ 2 048 px；解碼後合計 ≤ 宿主 `image_bytes`（§17.3a） | §9.5 |
| 粒子 | 每程式 ≤ 2 個粒子池、合計 ≤ 宿主粒子上限（最多 512 顆，§17.3a）；粒子池是唯一可以超過「值 ≤ 1024 格」的值 | `CANVAS.md` §8.12 |
| `fx_table`（合成音色 + 觸覺序列） | ≤ 64 筆；合成音色長度 ≤ 2 秒；觸覺序列 ≤ 16 段、≤ 2 秒 | `CANVAS.md` §9.2 |
| 同時發聲 | 8 聲部，輸出峰值 ≤ −12 dBFS | `CANVAS.md` §9.3 |
| `save` | ≤ 32 欄位、攤平 ≤ 256 格（`MSB1` ≤ 2 160 位元組） | §16.5a |
| `motion` | ≤ 10 Hz、量化 1/16 g、低通 τ = 0.25 秒 | `CANVAS.md` §7.5 |
| 幾何夾限 | §16.4 的表 | |

### 17.3 每個宿主

面積單位：1 單位 = view 面積的 1/64（§16.4）。

| 宿主 | 層級 | 頻率 | `start` | `tick` | 每事件 | `view`（靜態、硬性） | 狀態格 | `save` | 繪圖指令 | 面積 | 字形 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `keyboard.theme` | T1 | — | 烘焙共 2 000 000（對比取樣另計 4 000 000／上限 256 次，§8.4 a）；著色器每像素 ≤ 2 000 | — | — | — | 0 | 0 | — | — | 0 |
| `keyboard.canvas` | T2 | 宣告值，預設 30，最高 60 | 100 000（含 `state` 顯式初值與存入） | 40 000 | 8 000 | 80 000 | 1 024 | 256 | 1 024 | 1 024（16 倍畫面） | 256 |
| `deco.widget` | T1 | — | — | — | — | 200 000／項目；每天 ≤ 48 項目 | 0 | 0 | 256 | 768 | 256 |
| `deco.island` | T1 | — | — | — | — | 60 000／呈現位置；≤ 6 狀態 × 8 步 | 0 | 0 | 96 | 384 | 64 |
| `deco.lock` | T1 | — | — | — | — | 200 000／項目；每天 ≤ 24 項目 | 0 | 0 | 128 | 384 | 128 |
| `deco.icon` | T1 | — | — | — | — | 500 000／張；`glyph` 須為 `Icon` 子集且 ≤ 32 個值 | 0 | 0 | 512 | 768 | 16 |
| `deco.wallpaper`／`charge`／`pet`（Android 即時） | T2 | ≤ 30 | 100 000（含 `state` 顯式初值） | 30 000 | 4 000 | 40 000 | 512 | 256 | 384 | 384 | 64 |
| 同上（iOS 降級烘焙） | — | — | 100 000 | 30 000 × `poster` 格 | — | 40 000 | 512 | 0（海報用預設值） | 384 | 768 | 64 |
| `web.playground` | T2 | ≤ 60 | 200 000 | 80 000 | 8 000 | 80 000 | 1 024 | 256 | 512 | 768 | 256 |
| `kit` | T0 | — | — | — | — | — | — | — | — | — | — |

`web.playground` 模擬其他宿主時，套用**被模擬宿主**的列，不套這一列（`HOSTS.md` §18）。

### 17.3a 擴充能力的每宿主上限

空白 = 不授予（`HOSTS.md` §2.1）。`image_bytes` 是解碼後 RGBA8 位元組合計；鍵盤兩個宿主的值受 iOS 擴充套件記憶體目標（常駐 < 40 MB）約束。

| 宿主 | `image_bytes` | 粒子 | 計時器 | 聲部 | 觸覺序列 | `motion` | `save` 格 | 路徑點／view |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `keyboard.theme` | 6 MiB（烘成背景，MDL1 v3） | | | | | | | 4 096（烘焙期） |
| `keyboard.canvas` | 4 MiB | 512 | 8 | 8 | ● | ●（選擇性） | 256 | 4 096 |
| `deco.widget` | 4 MiB | | | | | | | 4 096 |
| `deco.island` | 1 MiB | | | | | | | 1 024 |
| `deco.lock` | 2 MiB | | | | | | | 2 048 |
| `deco.icon` | 4 MiB | | | | | | | 4 096 |
| `deco.wallpaper` | 16 MiB | 256 | 8 | | | ●（Android Live，選擇性） | 256 | 4 096 |
| `deco.charge` | 16 MiB | 256 | 8 | | | | 256 | 4 096 |
| `deco.pet` | 16 MiB | 256 | 8 | | | ●（選擇性） | 256 | 4 096 |
| `web.playground` | 16 MiB | 512 | 8 | 8 | ●（Vibration API） | ●（`DeviceOrientation`，選擇性） | 256 | 4 096 |

iOS 降級烘焙（`deco.wallpaper`／`charge`／`pet`）時，`particles.step` 與計時器在烘焙期照常決定性執行，結果烘進海報序列；`motion` 恆為零向量。

### 17.4 烘焙的總量上限

§14.3 的 2 000 000 只管 `BakeTheme`。`BakeViews` 的一次完整烘焙比它大一到兩個數量級，所以另訂（全部未驗證）：

| 項目 | 上限 | 說明 |
| --- | --- | --- |
| 一個元件的清單數 | ≤ 672 | 小工具最壞：每天 48 項目 × 7 天 × 尺寸與外觀，經內容雜湊去重之後。超過時烘焙器先提高 `refresh`、再減少涵蓋天數，並給資訊訊息 |
| 一個背景切片 | ≤ 20 000 000 燃料，而且 ≤ 10 秒牆上時間 | 烘焙是**可續傳的工作佇列**，先烘最近要顯示的項目；切片結束就把進度寫盤。iOS 的 `BGAppRefreshTask` 能給多少時間沒有文件上的硬數字（開發者論壇上 Apple 工程師的說法是「一般以 30 秒為準」，也有幾秒就過期的回報；未驗證），所以切片取 10 秒 |
| 動態島矩陣（使用者按「開始」時同步烘） | ≤ 24 000 000 燃料（336 份 × 60 000 = 20 160 000） | 先烘目前的狀態與步數（7 份），其餘在 app 還在前景時接著烘；來不及烘的呈現退回宿主的預設樣式 |
| 光柵成本（點陣圖後備與 Android 小工具） | 每份清單的「面積單位 ÷ 64 × 目標像素數」≤ 16 000 000 | large 小工具 3× 約 125 萬像素 × 12 層疊繪 = 1 500 萬。超過時先把光柵倍率從 3× 降到 2×、1× |
| 點陣圖後備的規模 | 每天 ≤ 8 個項目；只烘使用者實際加到主畫面的尺寸與目前的外觀 | 288 張全尺寸 PNG 既烘不完也放不下 |
| `views/` 目錄 | 繪圖清單 ≤ 2 MiB；點陣圖後備 ≤ 8 MiB | 8 MiB 是 8 個項目 × 2 個尺寸 × 約 500 KiB 的估計 |

數字的來由（都是推論）：

- `tick` 40 000：假設直譯器在 A 系列核心上每秒至少跑 2000 萬單位燃料（未驗證），40 000 約 2 ms，加上同樣大小的 `view`，一格約 4 ms，在 30 Hz 的 33 ms 裡留有餘裕，而且不在主執行緒。
- 面積 384 單位 = 6 倍畫面的重疊繪製。畫布是 2:1，光柵目標是 **384 × 192 px**（`UgcCappedMTKView` 的 384 × 264 上限裡放得下的最大 2:1，`UgcMetalDeckView.swift:6-9`），6 倍約 44 萬像素混合一格。
- 鍵盤擴充套件的記憶體上限 Apple 沒有文件；約 48 MB 只是規劃數字（React Native 文件，無出處），目標是常駐 < 40 MB，而模擬器峰值已經超過。VM 的 256 KiB 相對很小；真正的風險是畫布點陣圖與其他既有資源，所以 §8.6 第 8 點要求先釋放再進入。**L5 的出口條件之一就是在最舊的支援機型上從 `EXC_RESOURCE` 日誌量出真正的上限。**
- 小工具時間軸：每天約 40–70 次重新載入、項目間隔約 5 分鐘以上。每天最多 48 個項目；讀日期或電量的小工具預烘 7 天（`HOSTS.md` §4.4）；宿主把 `refresh` 夾到平台實際允許的範圍，並在 Studio 顯示「電量等資料在兩次烘焙之間是舊的」。

---

## 18. 一致性測試策略

| # | 測試 | 不變量 |
| --- | --- | --- |
| 1 | **舊路徑黃金語料** | 每個 2.1–6.0 樣本的 canonical JSON 在變更前後完全相同（C1） |
| 2 | **換檔頭差分** | 不含舊 C 著色器的 2.1–6.0 樣本把檔頭換成 `8.0`，JSON 逐位元組相同（C2；L1 已在 `tests/s4_legacy.rs` 透過 `--features legacy-differential` 驗證 2 組完整主題、28 個區塊別名、106 個插槽位置與 17 個文件主題展開）；含舊 C 著色器的 6.0 範本在 L1 換成 `8.0` 得 `E-SHD-008`，該項相容驗收移至 L2；檔頭換成 `7.0` 一律得 `E-VER-003` 不產生 JSON（§2.2）；舊測試中檔頭為 `6.0` 且含已廢棄 `stage` 的樣本換成 `8.0` 得 `E-SYN-004`（§2.4）。完整出貨主題黃金語料與裝置驗證仍待另行執行 |
| 3 | **名字衝突** | 沒有任何新項目名等於舊區塊名、別名或正規化同義詞（C3）；兩份別名表都要查 |
| 4 | **格式化不動點** | `format(parse(format(x))) == format(x)`；等價程式雜湊相同 |
| 5 | **決定性黃金** | 相同的（原始碼、種子、輸入日誌）在 N 格後的狀態雜湊，在 iOS arm64、Android arm64／x86_64、macOS 上相同；100 個隨機種子零差異 |
| 6 | **上界健全性** | 對隨機產生的 T1／T2 程式做性質測試：實測燃料、繪圖指令數永遠 ≤ 靜態上界 |
| 7 | **模糊測試**（`cargo-fuzz`） | 詞法器、解析器、檢查器、驗證器（隨機位元組）、VM（驗證器接受的隨機位元組碼）：不 panic、`create` 之後不成長、在燃料內結束 |
| 8 | **威脅矩陣** | 具名測試，每個都必須在預算內被擋下或被丟棄：巨大字面量、深巢狀、迴圈炸彈、遞迴、數值邊界、繪圖清單灌爆、**512 個旋轉的全畫面半透明漸層**、**384 條寬 160 的全畫面線**、**384 個尺寸 4000 的圖示**（面積預算與幾何夾限）、巢狀 `0..4096` 產生器（展開途中停）、指數型呼叫 DAG（成本分析記憶化）、**16 層倍增呼叫的著色器**（`E-SHD-007`）、`[[[[num;256];256];256];256]` 與逐層放大的陣列字面量（`E-LIM-005`，而且檢查器的記憶體不成長）、`for i in 0..4096 { removeAt(0); push }`（燃料照搬移格數扣）、8.0 檔頭配解析不了的 C 著色器（`E-SHD-008`）、附了手工 `.mdl` 的 `.meowcart`（被忽略） |
| 9 | **授予矩陣** | §8.1 的不變量是編譯期測試；有打字訊號的宿主沒有 `save`／`pads`／`touch`／`sfx`／`haptic` |
| 10 | **污染** | 任何從 CPU 到污染輸入函式的呼叫路徑都被拒絕（七個污染輸入，含 `energy`）；CPU 後備對污染輸入餵固定值；最後一次點擊 1000 ms 後，宿主餵給著色器的 `hitUV`／`hitAge`／`pressAge` 是歸零值（兩個平台各一條原生測試） |
| 11 | **著色器一致性** | 語料中的每個著色器發射成三個目標；`LEGACY` 輸出通過現行驗證器；MSL／AGSL 在裝置 CI 編譯；CPU 與 GPU 影像在容差內比較（CI 裝置是否可得：未驗證） |
| 12 | **重播器一致** | 同一批黃金 `.mdl` 在 Swift、Kotlin、Rust 三個重播器上的影像在容差內相同；文字寬度完全相同 |
| 13 | **成本表快照** | `cost 1` 的表是快照測試；任何更動都必須升語言次版本。表列的名字集合必須等於實作的內建函式與宿主呼叫集合 |
| 14 | **文件範例** | 本文與每份姊妹文件、每個提示模板（含 `AI_PROMPTS.md` 內嵌於 ````text` 模板中的 7 個 ` ```meow ` 區塊）的範例，都在 CI 裡通過真正的檢查器。**L1 實測結果（`tests/corpus/RESULTS.md`，2026-12-05）**：共 **108** 個語料案例，**107** 個通過、1 個列在允許清單（§9.5 的 `asset.image` 範例待修；0 略過），含 31 個規格文件區塊（26 個有效完整檔、5 個僅測決定性診斷的片段）、71 個文件網站區塊（27 個有效、44 個預期錯誤）與 6 個舊版分流／換檔頭樣本（3 個舊版分流、1 個有效換檔頭、2 個預期錯誤 `E-SHD-008`／`E-SYN-004`）。完整裝置黃金與出貨主題語料仍需後續里程碑另行執行 |
| 15 | **LLM 評測**（發布關卡） | 固定的需求集 × 選定的 LLM 型號；記錄首次有效率、一輪與兩輪修復後的有效率、kit 遵循率。門檻、樣本數與這個選擇的侷限在 `AI_PROMPTS.md` §11：只測少數型號，其他模型的表現一律未驗證。要在文法凍結**之前**建好。 |
| 16 | ~~**遷移**~~ **已取消**（2026-12-03） | 7.0 草稿廢棄，沒有遷移可測（§2.4）。編號保留不重用，其餘編號不變；「`7.x` 檔頭得到 `E-VER-003`」併入測試 2 |
| 17 | **舊客戶端** | 舊版 app 匯入 `MPT3-` 和 `.meowcart` 時乾淨地失敗（不崩潰、不半安裝） |
| 18 | **閃爍** | 反相棋盤（平均亮度不變）、飽和紅閃、全畫面 15 Hz 明暗交替：三者在每個 Live 宿主上實際顯示的畫面都符合 §16.4a；`step(0.5, fract(time * 8.0))` 的著色器在匯入時得到 `E-SHD-010` |
| 19 | **重播器健全性** | `fuzz_drawlist` 的語料（含 `size_bytes = 0`、非 4 的倍數、超出 `byte_len`、`op_count` 不符、`POLY` n > 16、`TEXT` 長度越界、`PUSH` 不成對）匯出成 Swift 與 Kotlin 的單元測試；三個重播器都整份丟棄，不卡住、不越界 |
| 20 | **輸出閘門** | 用相鄰的短字面量拼出被擋的詞、用 `fmt`／`draw.number` 在執行期拼出 7 位以上的數字、用 sprite 或矩形畫出 QR：在 `BakeViews` 宿主與海報上分別得到 `E-SAF-003`、`E-SAF-003`、`E-SAF-004` |
| 21 | **烘焙壓力** | 「每天 48 項目 × 3 個尺寸 × 12 層疊繪」的小工具：量完整烘焙的時間與峰值記憶體；中途殺掉 app 之後能續傳；點陣圖後備下自動降到每天 8 個項目 |

品質規則：`#![forbid(unsafe_code)]`、文件測試、沒有實測的數字標「未驗證」、被跳過的測試要列出且不能算通過。

---

## 19. 里程碑

每一階段都能獨立出貨。

**這一節是出口條件的唯一來源**。測試編號：數字是本文 §18；`T-`、`M-` 是 `CANVAS.md` §18；`H` 是 `HOSTS.md` §17。L3、L4 各分成兩段，L1 之後另有一個不出貨的探針 S1。

| 階段 | 內容 | 出口條件（全部要成立） |
| --- | --- | --- |
| **L0 整地** | skin crate 收斂成一份主幹；提交黃金語料；清掉提示模板裡的第三方遊戲名與相關識別字；**從主幹移除已廢棄的 7.0 草稿**：文法（區塊名與別名）、結構（`deckMode`、`effects.stage`、`effects.canvas`）與會打字的畫布區域（`key` 欄位）；把提示模板中的 `@meow 7.0` 字樣拿掉（§2.4） | 測試 1；skin crate 只有單一來源；用閘門的品牌清單掃過模板，零命中；主幹的原始碼與提示模板裡搜不到 7.0 草稿的識別字（`deckMode`、`effects.stage`、`effects.canvas`、畫布區域的 `key` 欄位）與 `@meow 7.0` 字樣 |
| **L1 前端與 T1 烘焙** | `lex`／`parse`／`norm`／`fmt`／`diag`／`check`／`bound`／`fold`／`expand`（含 `W-CON-001` 對比取樣與決定性數學核心）；`params`、`let`、插槽、產生器；Studio 滑桿與診斷介面；`MPT3-`；T-THEME；LLM 評測 v0（註：Rust 前端、WASM 包裝與文件語料 105/105 檢查已完成；Studio 介面、原生 FFI、`MPT3-` 與 LLM 評測仍為 L1 出口待辦） | 測試 1、2（不含舊 C 著色器範本）、3、4、6（T1）、7（前端目標）、8（編譯器部分）、9、14（文件與網站範例）、17、20（字面量部分）；H1、H2；測試 15 的基準數字達到 `AI_PROMPTS.md` §11 的 T-THEME 門檻；**鍵盤擴充套件的二進位檔與 L0 相同** |
| **S1 探針（不出貨）** | 一個**寫死在原生程式碼裡**的單鍵畫面（不經 VM、不經語言），放進 Android IME 的子 View 與 iOS 鍵盤擴充套件的 `MeowCanvasLayer` 雛形；只做內部建置 | M-01（擴充套件的記憶體上限與畫布點陣圖的峰值）、M-06（回到打字後第一個按鍵的延遲）有量測數字。目的是在投入 L4 之前先知道擴充套件內畫布的記憶體與延遲是否可行 |
| **L2 著色器** | 可上 GPU 檢查、污染規則、每像素燃料上界、`LEGACY` 發射器；舊 C 風格前端（含 C4a 與出貨 6.0 著色器範本換檔頭相容）；點擊位置輸入的 1000 ms 歸零；T-REACT；之後 `MSL`／`AGSL` 與 `energy`；Android 鍵帽圖集的 CPU 烘焙 | 測試 2（含 C 著色器範本）、10、11、18（著色器部分）；出貨中的 6.0 旗艦著色器能被新前端解析；真實著色器語料的重新解析成功率 ≥ 80%（提案門檻，未驗證；不到就先修前端再出）；T-REACT 達到評測門檻 |
| **L3a 繪圖清單與小工具** | `MDL1` 編碼器（面積計費、幾何夾限、驗證規則）、Rust 軟體重播器、Swift 與 Kotlin 重播器、T1 `view`、`deco.widget`、`kit.meow`、`.meowcart`、輸出閘門、T-DECO（小工具段） | 測試 12、14（`BakeViews` 範例）、19、20、21；H3（小工具）、H4、H5、H7、H8、H9、H10；**日期小工具在不打開 app 的情況下連續 7 天正確**（`HOSTS.md` §4.4）；T-DECO 的 `deco.widget` 達到評測門檻 |
| **L3b 其餘烘焙宿主** | `deco.island`、`deco.lock`、`deco.icon`（含 `glyph` 圖示烘焙）與各自的提示段 | H3（這三個宿主）、H6、H12；每個宿主的提示段各自達到評測門檻才出那個宿主 |
| **L4a VM 核心與主 app 播放器** | `MBC1`、編譯器、驗證器、VM、閃爍限制器（含擁有式 `Program` 重構）；主 app 內的鍵盤形狀播放器（四種 pad 版面都有）；T-CANVAS | 測試 5、6（T2）、7（`fuzz_verify`、`fuzz_vm`）、8（VM 部分）、13、14（T2 範例）、18（Live）；T-04、T-05、T-13–T-23、T-27；M-02、M-03 達到下表門檻，並據以修訂 §17；T-CANVAS 達到評測門檻 |
| **L4b 其餘 Live 宿主與內容管理** | Android 的 `deco.wallpaper`／`charge`／`pet`；檢舉、移除、兩層封鎖、條款；**撰寫 `SAFETY.md`**；年齡限制機制的評估。（第 2 版列在這裡的 `migrate7` 已取消） | H11（Android 部分）、H13；T-07、T-08；`SAFETY.md` 存在而且 §8.6 的每一條都對得到它 |
| **L5 鍵盤擴充套件內的畫布（只有隨附程式）** | `MeowCanvasLayer`；宿主橫條與底列；pad 版面 `none`／`one`／`two`（`keys` 是否一起出另行決定）；無完整取用也能用 | T-01–T-03、T-06、T-09–T-12、T-24–T-26、T-28；M-01、M-04–M-07 達到下表門檻 |
| **L6 擴充套件內執行使用者匯入的程式** | 經 App Group 載入、MAC 與驗證器、封鎖表同步 | L5 已上線至少一個版本；測試 7 的驗證器目標在擴充套件建置組態下通過；T-07 用匯入的喵罐重跑；主 app 播放器保留為 Studio 預覽（不導去 App 播放） |
| **L4c 擴充能力** | `while` 燃料、`draw.path`、混合模式、多行文字、`asset.image`、粒子、物理純函式、`sfx.synth`、`haptic.pattern`、計時器、`MSB1`、多點手勢、`motion`、`web.playground`；`MDL1` 第 2 版三端重播器 | 每一列的驗收測試通過；§18 測試 12 的黃金清單含第 2 版指令且三端逐像素在容差內；§8.6 第 12 點的否定測試全部通過；§17.3a 的每個上限有超限測試 |
| **L7（可選）** | 鍵盤主題的無狀態 CPU 反應層；每個里程碑審出的新能力 | 各自另開決策（補能力，不說不） |

**數字門檻（全部是提案；未驗證）。** 沒有數字的出口條件等於不會不通過，所以每一項都給一個起始值：

| 項目 | 門檻 | 不達標時 |
| --- | --- | --- |
| 首次有效率／兩輪修復後有效率（每份模板） | ≥ 60%／≥ 90% | 不出那份模板；改語法卡、正規化表或診斷 |
| 舊著色器重新解析成功率（L2） | ≥ 80% | 先修 C 前端 |
| 直譯器速度（M-02，最舊的支援機型） | ≥ 10 000 000 燃料／秒 | §17.3 的 `tick` 與 `view` 預算等比例下修，並重跑文件範例 |
| 一格總時間（M-03，VM + 重播，三個範例的最壞情況） | p95 ≤ 20 ms（30 Hz 的一格是 33 ms） | 降光柵解析度或頻率 |
| 畫布模式的記憶體峰值（M-01） | ≤ 量到的上限 − 8 MiB | 該機型不開擴充套件內畫布 |
| 回到打字後第一鍵的延遲（M-06） | p95 ≤ 8 ms（每鍵預算） | 不出 L5 |
| 小工具完整烘焙（測試 21） | 每個切片 ≤ 10 秒；7 天的日期小工具在 3 個切片內烘完 | 降每天的項目數 |

---

## 附錄 A　綁定的名字（姊妹文件必須完全一致）

| 類別 | 值 |
| --- | --- |
| 檔頭 | `@meow 8.0 [base current\|classic\|pixel] [for <host>]`；副檔名 `.meow`；圍欄 ` ```meow ` |
| 宿主 id | `keyboard.theme`（預設）、`keyboard.canvas`、`deco.widget`、`deco.island`、`deco.lock`、`deco.icon`、`deco.wallpaper`、`deco.charge`、`deco.pet`、`web.playground`、`kit` |
| 層級 | T0 `data`、T1 `pure`、T2 `live`（取消 T3 `free`；`while` 在所有 CPU 路徑合法，§6.3） |
| 頂層項目 | `cart`、`kit`、`params`、`struct`、`let`、`fn`、`state`、`save`、`sprite`、`on`、`view`；著色器區塊內的 `use` |
| 型別 | `num`、`bool`、`str`、`text`、`color`、`vec2`、`vec3`、`vec4`、`image`、`"a" \| "b"`、`[T; N]`、`list<T, N>`、struct（核心預先定義 `Particle`）；簽名裡的 `ref sprite`、`ref fn`；`TimerTag`（字串字面量） |
| 效果 | `pure`、`draws`、`acts` |
| 核心事件 | `start`、`tick`、`timer`、`pause`、`resume`；宿主事件 `press`、`release`、`touch`（`CANVAS.md` §7）；`action` 保留、8.0 沒有宿主授予 |
| 能力 | `draw`、`kit`、`time`、`rand`、`clock`、`date`、`battery`、`session`、`device`、`cats`、`text`、`pads`、`touch`、`save`、`sfx`、`haptic`、`asset`、`particles`、`motion` |
| 保留的命名空間與宿主函式名 | `time timer rand kit device box L draw path asset particles motion a11y pad touch sfx haptic clock date battery session`（§3.3） |
| 核心命名空間 | `time.tick`／`dt`／`t`／`rate`／`every()`；`timer.after`／`every`／`cancel`／`clear`／`active`／`remaining`（§6.7）；`asset.image`／`width`／`height`（§9.5）；純函式 `spring`、`spring2`、`integrate`、`collideCircle`、`collideBox`、`bounce`（§11.2）；`rand.next`／`range`／`int`／`chance`；`device.scheme`／`reduceMotion`／`lowPower`／`locale`；`kit.*`（§9.3）；`state.`；`save.` |
| 宿主常數（可當迴圈上界、可用在頂層 `let`） | `pad.count`、`pad.rows`、`session.steps` |
| 宿主 API（定義在姊妹文件，名字在這裡綁定） | `draw.clear rect rrect circle ellipse line tri poly arc text number sprite cat icon shade push pop translate rotate scale alpha clip clock timer progress textWidth`；`a11y(t, {value})`；`box.w`／`box.h`；`L.*`；`clock.hour`／`minute`／`dayFrac`／`at()`；`date.*`；`battery.level`／`charging`；`session.*`；`pad.*`；`touch.*`（含 `pinch`／`rotate`／`swipe`／`delta`）；`sfx.play`／`sfx.note`／`sfx.synth`；`haptic.tap`／`haptic.pattern`；`draw.path`＋`path.move`／`line`／`quad`／`cubic`／`close`、`draw.blend`、`draw.textBox`、`draw.textMetrics`、`draw.image`、`draw.particles`、`particles.emit`／`step`、`motion.available`／`gravity`／`tilt`（`CANVAS.md` §7.3、§7.5、§8.6、§8.9–§8.12、§9.2）。簽名與列舉：`HOSTS.md` §3；畫布的輸入與聲音：`CANVAS.md` §6、§7、§9 |
| `cart` 鍵 | 核心：`needs`、`rate`、`poster`；宿主：`pads`（`CANVAS.md` §6.2）、`posterLoop`（§8.5）、`sizes`、`refresh`、`entries`、`states`、`steps`、`session`（`HOSTS.md` §2.3） |
| 插槽 | `${expr}`，單位在外；只在烘焙期；`pct_or_unit` 位置必須寫 `%` 或 `x` |
| 著色器綁定 | `deckShader @ N% { use f }`、`capShader @ N% { use f }`；輸入名見 §10.2；污染輸入 `energy hitUV hitAge wpm combo tapCount pressAge`；發射目標 `LEGACY`／`MSL`／`AGSL` |
| 診斷代碼 | `E-`／`W-`／`N-`／`R-` + 類別 + 三位數，§12.3 |
| 檔案與格式 | `program.meow`、`program.mbc`、`program.mbc.mac`、`cart.json`、`integrity.json`、`views/*.mdl`、`views/index.json`、`poster.mdl`、`shade/*.rgba`、`kit.meow`；封包 `.meowcart`（對外只含 `program.meow`）；分享碼 `MPT2-`（不變）、`MPT3-`；位元組碼 magic `MBC1`；繪圖清單 magic `MDL1`（擴充指令用第 2 版，§16.4b）；存檔 magic `MSB1`（`save.msb`，§16.5a）；本機圖片 `assets/<sha256>.png`（§9.5） |
| Crate 與 FFI | `meowpuut-script`、`meowpuut-script-vm`；cargo feature `script`、`script-vm`；FFI 前綴 `mpl_`（§16.5） |
| 預算（綁定的數字） | token 6000；原始碼 32 KiB（T0 是 64 KiB）；值 ≤ 1024 格、型別巢狀 ≤ 4；烘焙期合併深度 `EVAL_DEPTH` ≤ 160（`E-LIM-003`）；診斷 ≤ 10 則、`N-NRM` 紀錄 ≤ 32 則；對比取樣 ≤ 256 次／4 000 000 燃料；著色器 ≤ 64 次迭代與 ≤ 2 000 燃料／像素；`draw.shade` 目標 ≤ 4；數字 ≤ 6 位、每 view ≤ 32 個數字字形；`a11y` 1 次、≤ 48 字形；點擊位置輸入 1000 ms 歸零；閃爍 ≤ 3 次／秒（8 × 4 格中 ≥ 8 格）；`sfx.play` 8／秒、`sfx.note` 16／秒、`haptic.tap` 8／秒、`sfx.synth` 24／秒、`haptic.pattern` 2／秒、`haptic.level` 變化 8／秒；8 聲部、−12 dBFS；計時器 8；圖片 4 張；粒子 ≤ 512；`fx_table` ≤ 64；`save` 32 欄位／256 格；路徑 1 024 動詞／3 072 點；`motion` ≤ 10 Hz、1/16 g；各宿主的列見 §17.3、§17.3a、§17.4 |
| 里程碑 | L0、L1、S1（探針）、L2、L3a、L3b、L4a、L4b、L4c、L5、L6、L7 |
| 文件 | `docs/mew/LANGUAGE.md`（本文，語法與語意的唯一來源）；`docs/mew/HOSTS.md`（宿主設定檔、繪圖簽名、封閉列舉、烘焙模型、kit）；`docs/mew/CANVAS.md`（`keyboard.canvas` 的唯一規範）；`docs/mew/AI_PROMPTS.md`；格式 `docs/mew/MBC1.md`、`docs/mew/MDL1.md`；版本與相容性 `docs/mew/VERSIONS.md`。**計畫中、尚未撰寫：`SAFETY.md`（L4b 的交付物）。** |

## 附錄 C　已知弱點

1. **自由度的天花板已打開，剩下的是刻意的。** `while`、混合模式、貝茲路徑、多行文字、本機圖片、粒子、合成音、觸覺序列、計時器、結構化存檔、多點手勢與傾斜向量都已進規範。仍然沒有的：堆積、閉包、遞迴、動態字串、map；它們換來靜態記憶體與可計量性。任何合理但寫不出來的點子，以「新能力 + 預算 + 安全規則」補上。
2. **鍵盤宿主沒有自由文字**，模型會頻繁踩到，只能靠診斷把它導回來；首次有效率會因此下降多少要等評測。
3. **全算術會藏錯。**
4. **靜態上界偏保守**，合法的 `view` 可能被拒，使用者要請 LLM 改寫。
5. **兩條著色器路徑長期並存**；舊著色器的重新解析成功率未知。
6. **三個重播器要對齊**，文字量測靠內建寬度表，可行性未驗證。
7. **烘焙宿主是近似**：小工具在兩個時間軸項目之間不會反應；電量可能是舊的。
8. **sprite 與向量圖無法離線審核。** 系統 UI 的仿冒偵測只是啟發式；畫布上真正的保護是腳本畫不到的宿主橫條，`deco.*` 上只有保留區，比較弱。輸出閘門（文字串接、QR）對 Live 宿主只是抽樣。海報可以被偽裝，不是審核依據。
9. **隱私論證靠宿主分區。** `energy` 與其他六個污染輸入仍然是打字衍生的訊號，只因為它們只進 GPU、而且位置類的在 1000 ms 後歸零才安全；任何未來的截圖、匯出或讀回像素的功能都必須排除打字畫面的著色器。
10. **所有預算、大小、速度都是估計。** 擴充套件的記憶體上限沒有文件，模擬器峰值已經超過 40 MB 的目標。
11. **LLM 可靠性是類推，不是量測。** 證據薄；評測工具是第一個該建的東西。評測只測少數型號（`AI_PROMPTS.md` §11）；使用者實際會用各家聊天 AI，其他模型的表現即使在評測完成後仍是未驗證。
12. **範例已完成前端靜態檢查，但尚未在執行期 VM 或實機運行。** 本文與姊妹文件全部 28 個 ` ```meow ` 區塊（23 個完整檔＋5 個片段）及 71 個網站範例均已通過 L1 Rust 前端語料檢查（105／105，見 §18 測試 14）；但 T2 執行期行為、裝置光柵與完整出貨主題黃金語料仍待 L2–L6 實測。
13. **程式騙得了人。** 畫布程式可以用線條畫出像鍵盤的東西、記下使用者按了哪些 pad。它沒有數位的輸出管道，但畫面可以被截圖或螢幕分享，聲音可以被旁邊的麥克風收到（`CANVAS.md` §5.6、§5.7）。
14. **閃爍限制器、輸出閘門、QR 偵測、亮度光柵的成本與誤判率都沒有量過。**
