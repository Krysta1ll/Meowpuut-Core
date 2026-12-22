# 鍵盤對等工具（H0）

比對兩組鍵盤擷取圖是否「看起來和量起來都一樣」，並判定每個狀態以**最差的一幀**為準。這是 `.resume/kb/parity/diff.py`（只比 iOS 對 Android）擴充而成的版本；像素度量（Metal 上的 SSIM 與 CIEDE2000）原封不動，`Metrics.swift` 與 `metrics.metal` 是同一份。

只用 iOS 模擬器與 Android 模擬器取圖；不碰實機；不改產品程式。工具本身只讀 PNG 與 manifest，不跑任何 App。

## 三種比法

```bash
python3 -I tools/parity/parity.py platforms <root>
```
`<root>/ios` 對 `<root>/android`，也就是原本的跨平台比對。兩邊的 Core revision 不同會報紅。

```bash
python3 -I tools/parity/parity.py pins --base <舊 pin 的執行目錄> --head <新 pin 的執行目錄>
```
同一個平台、兩個 pin。這裡 pin 不同是預期的，所以不報紅；報告頂端會寫出兩邊的 pin（appCommit、coreCommit、是否 dirty、二進位雜湊）。

```bash
python3 -I tools/parity/parity.py surfaces --keyboard <目錄> --preview <目錄> --still <目錄>
```
同一個 pin、同一個主題，在三個地方畫出來：真鍵盤、工坊預覽、衣櫥靜圖。兩兩比對（鍵盤＝預覽、鍵盤＝靜圖、預覽＝靜圖）；三邊的 pin 不同就報紅。比的狀態是 `scenarios.json` 的 `surfaces.states`。

共同選項：`--skip-a11y`（舊擷取沒有讀屏框，要比舊資料時用）、`--out <目錄>`（預設 `parity-out`，放 `report.html`、`summary.json` 與差異圖）、`--themes`、`--theme-list <themes.json>`、`--states`、`--appearances`、`--tier smoke|full`、`--catalog`、`--thresholds`。結束碼 0＝全部通過，1＝有紅，2＝manifest 本身有錯。

## 最差幀

一個狀態可以有好幾幀（連打、氣泡、升起動畫、記憶體警告前後）。每一幀各自比；狀態的結果由最差的一幀決定，報告頁會寫出是哪一幀、SSIM 與 ΔE₀₀ 超標比例，未通過的幀並排放兩邊的圖和差異圖。「最差」的順序：錯誤＞缺圖＞沒過＞SSIM 最低（再比超標比例最高）。

清單（`scenarios.json`）裡有、執行目錄裡沒有的主題×狀態×外觀×幀，是一行紅字，不是略過。沒有任何比對結果也算紅。

## 涵蓋的狀態（`scenarios.json`）

原本的 10 個：`idle`、`press_a_t0`、`press_a_t120`、`shift`、`symbols`、`candidates`、`ninekey`、`longpress`、`idle_t1000`、`idle_t5000`。

H0 新增：

| 狀態 | 比什麼 |
| --- | --- |
| `ipad_idle`、`ipad_symbols`、`ipad_candidates` | iPad／平板的版面（`device: pad`） |
| `landscape_idle`、`landscape_candidates` | 橫向 |
| `ninekey_press` | 九宮格按住一鍵（0 與 120 ms） |
| `space_press`、`return_press` | 空白鍵、換行鍵按住（0 與 120 ms） |
| `rapid_typing` | 連打，每 90 ms 一個字，共 8 幀，最差幀決定 |
| `balloon` | 氣泡從按下到升起的 4 幀 |
| `candidates_expanded` | 展開的候選格 |
| `memory_warning` | 警告前與警告後；另外要求同一次執行裡「警告後」和「警告前」一樣（不管另一邊怎麼樣） |
| `rise_a11y`、`ipad_floating_a11y` | 升起動畫中、iPad 浮動時的讀屏框 |

**讀屏框**：擷取列可帶 `a11y: [{id, label, rect}]`（像素）。`scenarios.json` 標了 `a11y: true` 的狀態要求兩邊都有；比兩邊同 `id` 的框（偏差 ≤ 0.5 px）、標籤相同，並且每一邊自己的讀屏框要落在它畫出來的同 `id` 的鍵上（≤ 0.5 px）。

## 擷取列的格式

跟原來一樣：`theme`（或 `themeId`）、`state`、`appearance`、`path`、`widthPx`／`heightPx`、`scale`、`clockMs`、`appCommit`、`keys[{id, rect, radius}]`（像素），可選 `glyphMask`。新增的欄位：

- `device`：`phone`（預設）或 `pad`。
- `frame`：這一幀在狀態內的標籤，沒寫就用 `clockMs`。一個狀態的多幀可以寫成多列，也可以一列帶 `frames: [{frame, path, clockMs, keys, a11y, ...}]`。
- `a11y`：見上。
- pin 可寫在每一列，也可以寫在 manifest 最上層（`appCommit`、`coreCommit`、`dirty`、`binaries`）。

畫布：`canvasWidthPx` 與 `scale` 由 `scenarios.json` 的每個狀態宣告（手機直向 1206 px、3 倍）；平板與橫向沒有宣告值，只要求兩邊畫布一樣大，**那兩種畫布的規格要由 M0 定了之後補進清單**。

## 門檻

`thresholds.json`：SSIM ≥ 0.98、ΔE₀₀ > 3 的像素 ≤ 0.5 %、鍵的幾何偏差 ≤ 0.5 px、讀屏框偏差 ≤ 0.5 px（C7a 的驗收數字）。三種模式可以各自覆寫。**M0 的基線數字還沒有，等有了再填進去**，工具不需要改。

## 自我驗證

```bash
python3 -I tools/parity/parity.py selftest
```

做一組合成的擷取，一次只弄壞一個地方，要求報告變紅；沒弄壞的、以及抗鋸齒大小的擾動，要求維持綠。共 19 項（各項的名稱與原因看輸出）：

- 一個 op 畫錯：鍵面顏色、陰影層。
- 幾何：鍵寬、圓角。
- 連打裡只有一幀錯（報告要指出是哪一幀）。
- 讀屏框偏移、缺漏、兩邊一起偏離畫出的鍵。
- 時間戳不對、缺一幀、缺整個狀態。
- 記憶體警告後的畫面和警告前不同（兩邊都一樣壞，只有同一次執行內的檢查抓得到）。
- 三處呈現其中一處不同。
- 跨平台的 Core revision 不同。
- 對照組：兩邊一樣；抗鋸齒擾動。

每一項還要求報告頁有紅（或綠）的橫幅、結束碼對、並且報告裡寫出對的原因。

**這些弄壞發生在擷取資料上**。把真的 MDL1 op 改壞、重新渲染再比，需要兩端的渲染器或 Core 的參考光柵（`crates/meowpuut-kdl/examples/kdl_goldens.rs`），那是取圖端要做的事；這裡證明的是：弄壞之後，工具看得見，也會變紅。

## 沒做的與待補

- **取圖端**：兩端模擬器的擷取程式要能產出上面這些新狀態與新欄位（`device`、`frame`、`a11y`、多幀）。擷取程式在主機 repo（iOS Lab App、Android 模擬器腳本），改它們要另開 worktree，這包沒有動。
- **平板與橫向的畫布規格**、**M0 基線**：見上。
- **與原工具的對照**：用現有的跨平台擷取（classic、current 的 idle、press_a_t120、symbols、candidates，淺色）跑過，每一項的狀態與 SSIM 和原工具的 `summary.json` 逐位相同。差別只有新的紅字：舊擷取沒有讀屏框，所以標了 `a11y` 的狀態會多一條 `missing a11y frames`（`--skip-a11y` 可關掉）。
- `--resume`（原工具的重用舊分數）沒有搬過來，要重算全部。
- 像素度量要 Apple M 系列的 Metal 裝置（原工具只接受 M4；換到 M5 Max 後放寬成任何 Apple M）。不同世代的 GPU 浮點結果可能差在 1e-6 左右，門檻吸收得掉；要比較兩次執行的分數時，用同一台機器。
