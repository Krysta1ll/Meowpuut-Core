# 版面 fixture：主機現行幾何的期望值（C3f）

C3 把鍵盤版面改由 Core 計算，驗收條件是 Core 的輸出和兩端主機現在的版面一致，誤差 ≤ 0.01 pt。這個資料夾是 C3 比對 harness 要讀的期望值。每個 case 一個 JSON 檔：

- `android/<case>.json`：224 個
- `ios/<case>.json`：238 個

**數字的來源。** 數字不是手抄的。`gen/` 裡的產生器把主機自己的幾何原始碼原封不動編譯，再照主機 view controller 的組法呼叫，然後輸出 JSON。主機 repo 全程唯讀：原始碼用 `git show <ref>:<path>` 取到暫存資料夾編譯，不動主機的 checkout。

| 平台 | 主機分支 | commit | 編譯的主機檔案 | 組法依據 |
| --- | --- | --- | --- | --- |
| Android | `release/next-android-2` | `af8f44d`（幾何檔案與 C3 用的 `1ebd443` 相同） | `ime/Geometry.kt`、`ime/Keys.kt` | `KeyboardView.kt` 的 `metrics()`、`onMeasure`、`onLayout`、`glyphLayout` |
| iOS | `release/next-ios-2` | `0391708` | `KeyboardGeometry.swift`、`KeyboardKeys.swift`、`CandidateStripLayout.swift`，再加上 `scripts/test-ios.sh` 編 KeyTouchModel 測試時用的那組檔案 | `KeyboardViewController.relayout` |

每個 case 的 `source` 欄位會寫出產生器、主機分支、完整 commit、編譯了哪些檔案、組法對應的行號，以及交叉核對了哪些主機測試斷言。

## 重新產生

```bash
bash crates/meowpuut-kdl/tests/fixtures/layout/gen/run-android.sh ../Meowpuut-Android
```

```bash
bash crates/meowpuut-kdl/tests/fixtures/layout/gen/run-ios.sh ../Meowpuut-iOS
```

兩支腳本都可以在最後多帶一個 ref 參數，預設值是上表的分支。需要的環境：

- **Android**：`~/.gradle/caches` 裡要有 Kotlin 2.2.10 編譯器 jar（App 編過一次就會有），以及一個 JDK（預設用 Android Studio 的 JBR）。不需要 gradle、模擬器或實機。
- **iOS**：在本機用 `xcrun swiftc` 編成 macOS 程式，跟 `scripts/test-ios.sh` 跑鍵盤單元測試的方式一樣。不需要模擬器或實機。

**跑的時候會檢查什麼。**

- 產生器會重驗一部分主機測試的斷言（見下節），任何一條不符就失敗，不會寫出檔案。
- 每個 case 都會檢查：命中區把每一列從左緣到右緣鋪滿、相鄰兩列首尾相接、最後一列收在鍵區底部。
- 這次沒寫到的舊檔會被列出來並報錯，要隨刪掉 case 的那個改動一起手動移除。腳本本身不刪任何檔案。

**`gen/android/Stubs.kt` 的範圍。** 它只補 `Geometry.kt`／`Keys.kt` 引用、但與幾何無關的型別：字串、貓精靈的錨點、玻璃外框、注音動態頁對 engine 的按鍵碼。被 stub 的部分不影響任何輸出數字。例如 `CatPlacement` 的錨點 x 不輸出，只輸出 frame。

## case 矩陣

case 名稱格式為 `<頁>-<idiom>-<寬>-<cats|plain>`。

**頁（14 種）**：pinyin、english、zhuyin、zhuyin-english、zhuyin-symbols1、zhuyin-symbols2、zhuyin-initials、zhuyin-finals、pinyin-symbols1、english-symbols2、japanese-symbols1、ninekey、ninekey-numbers，以及兩端各一個專屬頁：
- Android：pinyin-expanded（候選面板展開，底列多一顆刪除鍵）。
- iOS：pinyin-globe（`needsGlobe`，底列多一顆地球鍵）。

**寬度**

| 平台 | 寬度（pt 或 dp） |
| --- | --- |
| Android | phone 320／360／375／393／411／430／480，landscape 800／852，wide 600／900，pad 820／1024 |
| iOS | phone 320／375／393／402／440，landscape 667／852／932，wide 600／900，pad 744／820／1032／1376 |

**cats 與 plain**

- `cats`：顯示貓，玻璃形狀用雲（`rim = 0.16`）。只有 393 這個寬度改用經典雲的「貓抱兩端」坐法（`edge_seating = true`），所以兩種坐法都有涵蓋。
- `plain`：不顯示貓，玻璃形狀用膠囊（`rim = 0`）。只在 393、852、820 三個寬度產生。

## 格式（`schema = "meowpuut-layout-fixture/1"`）

**座標系**

- 原點都在左上，y 向下；單位是邏輯點（iOS pt、Android dp）。
- 鍵的 `rect`／`hit`、`deck`、`bar`、`region1`、`glass`、`candidate_row`、`chevron`、`candidate_target`、`expand_target`、`edge_cats`、`row_centers`：用鍵盤 view 座標，等同 `MLY1`。
- `candidate_cells`：用候選列座標，原點是 `bar` 的左上角，等同 `MLC1`。`bar` 是玻璃框，所以這個原點是玻璃框的左上角，不是 view 的原點。

**`input`**

| 欄位 | 意義 |
| --- | --- |
| `idiom`、`idiom_code` | idiom 名稱與代碼：phone 0、landscape 1、wide 2、pad 3（同 `MLI1.idiom`） |
| `orientation` | portrait、landscape 或 any。主機版面只看 idiom 與寬度，不看方向；所以 wide 和 pad 填 any |
| `platform` | `android` 或 `ios`（頂層也有一份） |
| `view_w` | 鍵盤 view 寬 |
| `view_h` | 鍵盤高：bar 高 + 鍵區高（iOS 再四捨五入到整數 pt，同 `wanted`） |
| `safe_area` | 安全區內縮 `[左, 上, 右, 下]`，全部為 0 |
| `ime`、`english`、`page`、`page_id` | 輸入法、是否英文、頁；`page_id` 照 LAYOUT.md §2.4 |
| `form` | `ime` 或 `nineKey`，照 LAYOUT.md §2.5 推導 |
| `floating`、`handwriting` | 全部為 false，見「沒有涵蓋的部分」 |
| `cats`、`rim`、`edge_seating` | 貓是否顯示、玻璃上緣的位置、是否為抱兩端坐法 |
| `rows`、`base_rows`、`reference_columns`、`keys_width` | 這頁的列數、高度基準列數、基準欄數、鍵區寬 |
| `slots[]` | `MLI1` 槽位（列優先）：`row`、`col`、`role`、`class`、`flags`、`units`、`align`。`align` 的編碼是 1 centered、2 justified、3 splitEdges（0 是 auto，主機不用）。同樣的槽位欄位在 `expect.keys[]` 也有一份，方便對照 |
| `emoji_lit`、`expanded`（Android）；`pad`、`needs_globe`（iOS） | 平台專屬的鍵組情境 |
| `candidate_texts`、`candidate_japanese`、`candidate_measure`、`candidate_paw`（只有 iOS） | 候選格的量測輸入，見下節 |

**`expect`**

| 欄位 | 意義 |
| --- | --- |
| `bar` | 玻璃框 `[x, y, w, h]`，view 座標，和 `MLY1.bar` 同義（與 `glass` 相同的矩形） |
| `region1` | 整個候選區 `[0, 0, view 寬, bar 區高]`，也就是 `MLY1` 之外另外量到的整個候選區域 |
| `deck` | 鍵區 `[x, y, w, h]`。x 是鍵區在 view 中置中後的位置：九宮格與數字鍵盤夾到 460，wide 夾到 768 |
| `metrics` | 主機最後實際使用的度量：`keyHeight` 已經取整，取整剩下的餘數已加進 `bottom_padding` |
| `rows[]` | 每列的 `align`（`centered`／`justified`／`splitEdges`）、`refcols`、`units`；iOS 另有 `edge_gap` |
| `keys[]` | 每顆鍵：`id`（格式為 `r<列>c<欄>`）、`label`、`rect`、`hit`，以及 `MLI1` 槽位欄位 `row`、`col`、`role`、`class`、`flags`、`units` |
| `row_centers` | 字景用的每列中心 y，算法照主機（見下方說明） |
| `glass`、`candidate_row`、`chevron`、`pill_height`、`font_size`、`status_font_size`、`bar_scale`、`max_candidate_width` | 候選列的各項幾何與字級 |
| `candidate_target`、`expand_target`（只有 Android） | 候選與展開鈕的觸控區 |
| `candidate_room`、`cat_seating_pending`、`before_cat_seating`（只有 iOS） | 候選可用寬度；貓入座是否會移動候選列與展開鈕；入座前的值（見「沒有涵蓋的部分」） |
| `edge_cats` | 抱兩端坐法時米米莫、莫莫與尾巴的 frame；其他坐法為 null |
| `candidate_cells` | 候選格；Android 為 null（原因見「沒有涵蓋的部分」） |

`row_centers` 的算法：取輸入法的 base rows 格線，加上 bar 高，**不是**取這一頁實際的鍵列。主機的依據：
- Android `KeyboardView.glyphLayout()`：`metrics(rowsShown = baseRows).rowCenters(baseRows)`
- iOS `relayout` 的 `baseRowCenters`

所以注音的英文頁與符號頁只有 4 列鍵，卻仍然給 5 個中心值。

`tolerance_pt` 一律為 0.01。

**數值精度。** Android 的數字是 Kotlin `Float` 的最短表示；iOS 是 `CGFloat`（Double）。所以同一個量在兩端可能差到 1e-4 左右（例如 `313.20557` 對 `313.205549`），都在容差內。

**MLI1 欄位的對應**

| 欄位 | 對應方式 |
| --- | --- |
| `role` | space → 3；accent → 2；utility 與 Shift → 1；其餘 → 0 |
| `class` | space 1、return 2、delete 3、shift 4、語言鍵與地球鍵 5、換頁鍵 6、表情與顏文字 7、utility 樣式的文字鍵（標點）8；其餘 0。iOS 的 `.dismiss`（iPad 收鍵盤）與 `.retype`（九宮格重輸）在 `MLI1` 沒有對應類別，目前記為 0 |
| `flags` | bit1 enabled；bit2 has_menu（Android `holdsStrip`，iOS `hasMenu`）。bit0 required 不是主機的概念，主機程式裡沒有哪些鍵是「必要鍵」的定義，所以一律為 0，由 C3 依 E-LAY-001 自行決定 |

## 交叉核對過的主機測試斷言

產生器每跑一次都會重算以下斷言；任何一條不符就失敗。

**Android（`release/next-android-2`）**

- `GeometryTest.kt:122-129`：命中區鋪滿每一列，相鄰兩列相接。每個 case 都檢查。
- `GeometryTest.kt:154-158`：393 寬的字母頁，q 鍵 x = 3、寬 = (393−6−54)/10；Shift 從 3 開始；刪除鍵右緣在 390。
- `GeometryTest.kt:336-337`：橫向 bar 高 62、平板 bar 高 92。

**iOS（`release/next-ios-2`）**

- `KeyboardGeometryTests.swift:387-405`：393 寬 bar 高 80、玻璃從 4 到 389；橫向 bar 高 62、iPad bar 高 92；4 列與 5 列的鍵度量。
- `CandidateStripLayoutTests.swift:101-103`：長候選佔列寬 70%；兩字詞 59 pt、單字 39 pt。
- 每個 case 都檢查命中區鋪滿每一列、相鄰兩列相接。

**與 C3 原始輸出的比對**：產生器最初由 C3 寫成、輸出文字格式。該輸出中所有鍵的 frame／hit、bar、度量，都和這裡的 JSON 逐數一致。

**這次修正的地方**

- Android 原產生器的 `row_centers` 取的是這一頁的實際列數，主機取的是 base rows。注音英文頁和注音符號頁共 48 個 case 因此不同，這裡已改成和主機一致。iOS 原本就一致。
- Android 原產生器把 `KeyContext.emoji` 設為 true，這代表表情面板開著、表情鍵亮起來，不是平常的狀態，還會讓兩端的 `role` 平白不同。已改成 false。

**沒有跑的部分**：主機的完整測試套件（gradle 的 `GeometryTest` 等，以及 `scripts/test-ios.sh`）沒有實際執行，只重驗了上面列出的那幾條斷言。

`CandidatePickTest.kt` 檢查的是點到的候選字是否正確，跟幾何無關，所以沒有任何值取自它。iOS 的「既有快照」是 `ios-keyboard-shots.sh` 在模擬器上截的圖，不是數字，也沒有用。

## iOS 與 Android 本來就不同的地方

兩端同名的 case 共 130 個：

- **64 個**：所有鍵的 frame／hit、`role`／`class`／`flags`、`bar`、`deck`、玻璃、候選列、展開鈕、`row_centers`，兩端都在 0.01 以內一致。
- **其餘 66 個**：差異全部來自底列的鍵組不同（下表第 1 至 3 項）。鍵數不同，同一列其他鍵的寬度就跟著不同。

| # | 差異 | Android | iOS |
| --- | --- | --- | --- |
| 1 | pad 的每一頁 | 沒有收鍵盤鍵 | 底列最後多一顆收鍵盤鍵（`.dismiss`，1.25 單位） |
| 2 | 符號頁底列 | 返回、表情、空白、換行 | 返回、顏文字 `^_^`、表情、空白、換行，多一顆顏文字鍵 |
| 3 | 九宮格數字頁 | 4 列都用九宮格列規格 `[0.7, 1, 1, 1, 0.7]`；底列是「九鍵 , 0 . 換行」 | 底列是一般的 keypad 底列 `[1.45, 1.45, 0, 1.45, 1.75]`：「符號 九鍵 空白 中/英 換行」 |
| 4 | 專屬鍵 | 候選面板展開時底列多一顆刪除鍵（`pinyin-expanded`）；完全沒有地球鍵 | `needsGlobe` 時底列多一顆地球鍵（`pinyin-globe`）；沒有展開刪除鍵 |
| 5 | 候選格 | 用裝置的 `TextPaint` 量字寬（`CandidateBarView.layoutRow`），不是純函式 | `CandidateStripLayout` 是純函式 |
| 6 | 觸控區 | 有 `candidateTarget`／`expandTarget`（輸出在 fixture） | 沒有這兩個函式；由 `topTouchExtension`、`excludedTopRect` 處理 |
| 7 | 執行時取整 | 高度與鍵區 x 在執行時取整到整數 px（`roundToInt`；x 是整數除法），誤差 ≤ 1 px／density。fixture 給的是取整前的 dp | 沒有這一步 |

## 沒有涵蓋的部分（推算不出來，或不在這一包，不用猜的填）

- **Android 候選格**：寬度取決於裝置字型的量測（`TextPaint`），主機沒有可以在 JVM 上算的純函式。所以 `candidate_cells = null`。
- **iOS 候選格的真實寬度**：真實寬度取決於系統字型（`CandidateTextMetrics.width`）和 SF Symbol 的寬度（`paw`）。這裡改用主機測試的合成量測：全形字 20 pt、拉丁字 11 pt、paw 9 pt（`CandidateStripLayoutTests.swift:15-21`）。合成量測只拿來驗證排列與限寬規則，不代表真機上的寬度。
- **iOS 有貓、但不是抱兩端坐法**：`placeCats`／`reservingCatSpace` 會依當天入座的貓（日期、節日、坐法設定）移動候選列和展開鈕，這是動態的。這些 case（`cat_seating_pending = true`，共 182 個）的 `candidate_row`、`chevron`、`max_candidate_width`、`candidate_room`、`candidate_cells` 都是 null，比對用的欄位不會拿到入座前的值。入座前的 `CandidateRegionLayout` 值放在 `before_cat_seating`，只供參考。玻璃框、鍵區不受入座影響，照常給。抱兩端坐法與 plain 不受影響。
- **iOS 寬螢幕的 split 與 merged 兩種 deck**（`KeyDeckPlan`、`WideDeckFrame`）：沒有產生，wide 只有 classic。`MLI1.deck_plan` 的期望值要另外補。
- **浮動模式**：
  - Android 的浮動模式會依系統量到的高度把 `keyHeight` 縮短（`KeyboardView.onMeasure` 的 floating 分支）。
  - iPad 的浮動鍵盤走 phone idiom，寬 320。
  - 這兩者都取決於系統實際給的高度和情境，沒有產生 case。
- **手寫**：兩端主機都沒有手寫頁（`page_id 0x0021` 尚未實作），沒有期望值可抽。
- **非零 safe area、dock 高度調整與底部間距、`KeyboardHeight` 的 compact／tall、iOS 的 `heightOffset`、文字大小、UGC 主題的度量**：都沒有產生。組法已寫在 `source.composition` 所指的行號。
- **觸控政策**：以下都是行為規則，不是矩形，fixture 只給 `hit` 鋪磚，`resolveDown` 的期望值要等 C3 的 T-14 一致性測試在 App 端取得。
  - Android `KeyTouchGridSoA.resolveDown` 的各種邊距與救援常數：`UTILITY_PROTECTED_MARGIN_DP = 3`、`SPACE_TOP_PROTECTED_MARGIN_DP = 2`、`DISABLED_INNER_INSET_DP = 2`、`CHARACTER_GUTTER_REACH_DP = 11`、`UTILITY_YIELD_BIAS_DP = 4.5`。
  - `topTouchExtension`。
  - iOS 的 `touchOutset`、`excludedTopRect`。
