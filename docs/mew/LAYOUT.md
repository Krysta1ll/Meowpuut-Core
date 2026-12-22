# Mew 版型契約 v2（LAYOUT）

狀態：規範，C0 凍結（2026-12-06）。取代 `.resume/kb/mew-layout/CONTRACT-v1.md` 的「鍵帽不旋轉、只能 nudge」。v1 沒有出貨，所以這份就是 `MLI1`／`MLY1`／`MLC1` 的第 1 版。
相關：[MDL1.md](MDL1.md)（繪圖清單）、[THM.md](THM.md)（`LAYO` 區段）、[HOSTS.md](HOSTS.md) §5（`keyboard.theme`）、`crates/meowpuut-ffi/include/meowpuut.h` 的 `MEOWPUUT_MEW_V2_DRAFT` 區塊（C 宣告草稿）。

v1 保留的部分：文法與選擇器、驗證矩陣、高度遞減、`row_centers`、region 1 聯集、未選中候選格的底板、touchable rect、舊 `layout.*` 欄位的對應。這份只寫 v2 的完整契約，v1 沒變的地方也重寫一次，讓這份文件自成一體。

## 1. 誰擁有什麼

| 東西 | 唯一真相 | 不歸版型管 |
| --- | --- | --- |
| 有哪些鍵、按下輸出什麼 | App 與 Core 輸入法（槽位表，經 `MLI1` 傳入） | 主題不能增刪鍵，也看不到字 |
| 鍵帽、候選格、展開鈕、閒置列項目、貓的位置、角度、形狀、命中區 | Core 版面解（`MLY1`、`MLC1`） | App 不再自己算幾何（I1b／A1b 切換後刪除 App 端幾何） |
| 顏色、材質、動畫 | `MODL` 與 MDL1 | 版型只給樣式索引 |
| 候選字串的省略 | App（依 `text_max_w` 做中間省略） | Core 不量真字型 |

版型函式只在主 app 編譯時求值，鍵盤擴充套件只讀 `THM1` 的 `LAYO` 區段做封閉解，**從不求值 Mew**。

## 2. 文法（擴充 `layout {}`，全部是宣告行）

```mew
layout {
  deck: grid | split <gap%> [tilt 0] | arc <radius> <sweep> | hex | keypad
  pitch: gap 6 row 11 margin 3 top 8 bottom 4
  stagger: 0 0.5u 1.5u 0
  height: 100% min 85% max 130%
  height nineKey|panel|handwriting|float: <N>% [min <a>%] [max <b>%]
  shape: rrect 8.5 | path <動詞…>
  hit: path <動詞…>
  legend: upright | follow
  balloon: upright | follow | above | inset | none
  key <選擇器>: shape … | size 0.9u x 1row | span 2u | nudge 0.25u 0row | fill @tok | ink @tok | legend 0.8
  place <選擇器>: <x> <y> <w> <h> [rot <deg>] [pivot <cx> <cy>] [z <n>]
  bar: line 46 | arc <r> <sweep> | column left|right <w> | float <w>% [x <x>%] [y <y>%] [h <h>%] | path <動詞…>   // 鍵盤今天只畫 line／float（§14.6）
  cells: single | wrap 2 ; gap 4 ; pad 9
  cell <選擇器>: pill | rrect r | rect | circle | hex | ticket | none [plate 0–100%] | fill @tok | ink @tok | rot <deg> | tangent
  cell n=<K>: place <x> <y> <w> <h> [rot <deg>]
  chevron: end | start | top | cat | none [34]
  idle mark|status|undo|toggle: <shape> <size> | place <x> <y> <w> <h> [rot <deg>]   // 鍵盤今天不照做（§14.6）
  cat 米米莫|莫莫: place <x> <y> <h> [rot <deg>] | anchor key=<r.c>|cell=<n>|bar <start|end|top>   // 鍵盤今天不照做（§14.6）
  for zhuyin|keypad|symbols|numpad|pad|landscape|float { … }
  for page <id> { … }          // 只作用在 MLI1.page_id == <id> 的那一頁（§2.4 的 id，十進位或 0x 十六進位）
}

layout keys(k) { … }   // 純函式；見 §2.3
```

### 2.1 單位與數值
- 長度：`%`（相對 view 寬，`y` 與 `h` 相對可用高）、`u`（基準鍵寬）、`row`（基準列高）、`pt`。`place` 的四個值可以混用單位，擴充套件依實際寬度換算，所以同一個斷點內寬度連續變化也正確。
- `rot`：−180°…180°，順時針為正（與 MDL1 一致）。`pivot` 是旋轉中心，預設是框的中心；Core 把 pivot 折進輸出的 `cx, cy`，輸出永遠是「繞自身中心轉 `angle`」。
- `z`：0…65535，預設 0；同 z 時槽位順序在後的畫在上面。
- `nudge` 不再有上限意義：|dx| ≤ 0.5u、|dy| ≤ 0.25row 仍是 `nudge` 自己的範圍，大位移請用 `place`。
- `${param}` 只能代入烘焙時就固定的常數，且必須宣告 `in a..b`（E-SLT-001 只擋執行期的值）。
- 路徑動詞與 MDL1 `PATH_EX` 相同（M L Q C Z），座標是鍵的本地座標（原點在框中心、未旋轉），每個 `shape path` 最多 32 個動詞，`bar: path` 最多 16 段三次貝茲。

### 2.2 選擇器
- 鍵：`role=character|utility|accent|space`、`class=space|return|delete|shift|lang|page|emoji|punct`、`row=N|odd|even`、`col=N|odd|even`、`slot=r.c`、`edge=first|last`、`half=left|right`。選擇器永遠不能用字元或標籤（`LANGUAGE.md` §8.2、§10.3）。
- `slot=r.c` 只在一頁裡有意義（別頁的 r.c 是另一顆鍵）：寫在 `for page <id> { … }` 裡。工坊一律這樣寫，寫在它編輯的那一頁；頂層的 `slot=` 規則是舊工坊的輸出，一律不套用（§14.2）。
- 候選格：`selected`、`first`、`n=K`（K ≤ 16）、`odd`、`japanese`、`continuation`、`kind=cand|pred|mark|undo|status|slip|calc`。
- 新的鍵名一律先登記到 `theme_keys.rs`，否則報 E-KDL-001。

### 2.3 版型函式 `layout keys(k)`
- 輸入（唯讀記錄 `k`）：`row`、`col`、`role`、`class`、`half`、`edge`、`idiom`、`page`、`text_step`（字級級距 0…6，由 `text_scale` 量化）、作者宣告的寬度斷點（最多 6 個）、`params`。
- 輸出：與 `place` 相同的欄位（混合單位）＋可選的 `shape`、`hit`、`legend`、`balloon`、`z`。
- 只在主 app 編譯時求值，只展開函式實際讀到的輸入組合。燃料：每次 ≤ 200 000，一個主題合計 ≤ 20 000 000，背景執行，目標 ≤ 300 ms。`LAYO` 去重後 ≤ 256 KiB，超過報 E-BUD。
- `place slot=…` 永遠蓋過函式的輸出。
- 擴充套件遇到編譯時不存在的頁（App 新版加的頁）：用主題的宣告式規則解並設 `MLY1.flags` bit0，不退回內建格線；主 app 下次啟動時重編。

### 2.4 頁面 id（`MLI1.page_id`）
| id | 頁 | 來源 |
| --- | --- | --- |
| `0x0000` | 字母 | iOS `KeyboardKeySet.Kind.letters` |
| `0x0001` | 注音（完整） | `.zhuyin` |
| `0x0002` | 注音聲母（動態） | `ZhuyinDynamic` |
| `0x0003` | 注音韻母（動態） | `ZhuyinDynamic` |
| `0x0004` | 九宮格 | `.nineKey` |
| `0x0005` | 數字 | `.numbers` |
| `0x0010 + n` | 符號第 n+1 頁（n = 0…15） | `.symbols(n)` |
| `0x0020` | 表情與剪貼簿面板（只有面板上的功能列槽位） | App 面板；I1b／A1b 接上 |
| `0x0021` | 手寫（只有功能列槽位） | App 面板；I1b／A1b 接上 |
| `0x0080`–`0x00BF` | Android 專屬頁 | A1b 登記，同時指定 §2.5 的高度型態（見 C0-gaps） |

寬螢幕的分離／合併不是頁，是 `MLI1.deck_plan`。新頁一律先登記在這張表，再出貨；表外的 id 走 §2.3 最後一條。

### 2.5 各型態高度
同一個輸入法的各頁（注音／ABC／123）一定同高；九宮格、表情與剪貼簿、浮動、手寫可以各自不同高，範圍 80–140%。

```mew
layout {
  height: 104% min 90% max 130%        // 型態 ime：輸入法各頁共用
  height nineKey: 112%
  height float: 92% max 110%
}
```

- **型態由 Core 從 `MLI1` 推導，App 不傳**：`idiom = 4`（浮動）→ `float`，不論哪一頁；否則 `page_id = 0x0004` → `nineKey`、`0x0020` → `panel`、`0x0021` → `handwriting`；其餘（`0x0000`–`0x0003`、`0x0005`、`0x0010`–`0x001F`，以及登記為鍵盤頁的 Android 頁）→ `ime`。
- **100%** = Core 內建的預設高 `default_h(idiom, base_rows)`。C4b 把兩端現行的預設高搬進 Core，之後這張表是唯一真相。同一型態的各頁，App 必須送相同的 `base_rows`，所以注音和 ABC 切換時高度不會跳。
- **預設**：沒寫的型態沿用 `height:` 那一行；`height:` 也沒寫 = `100% min 80% max 140%`。只寫 `N` 時，`min`／`max` 沿用同一個預設。
- **編譯時（E-LAY-015）**：`N`、`min`、`max` 都必須在 80–140%，且 `min ≤ N ≤ max`；`height` 只能寫在 `layout {}` 頂層，寫在任何 `for …` 區塊裡都報錯（同輸入法各頁同高是文法保證的，不靠事後檢查）；用 `${param}` 時，`in a..b` 必須落在 80..140 內。
- **resolve 時 Core 夾範圍**：`p = clamp(N × MLI1.height_pref, min, max)`，`wanted_h = default_h × p / 100`，`min_h = default_h × min / 100`。`height_pref` 超出 0.8–1.4 → `MKD_E_LAYOUT_INPUT`。因為 `[min, max] ⊆ [80, 140]`，使用者的高度偏好也推不出 80–140%。
- 系統少給高度時依 §9 縮，縮到低於 `min_h` 才退回。

## 3. 位元組格式

共通規則：
- little-endian；`f32` 是 IEEE-754；座標是鍵盤 view 的邏輯點，左上原點、`+x` 向右、`+y` 向下、角度是順時針弧度（與 MDL1 相同）。
- 每個格式的固定標頭都帶 `header_size` 與記錄大小（`*_size`），讀取端拒絕它不認得的大小；同一個 `version` 內這兩個值是常數。
- 所有偏移量（`off_*`）從檔案開頭算，4 位元組對齊；所有區段都必須落在 `byte_len` 內，且彼此不重疊。
- 任何 `f32` 必須是有限值（E-LAY-008）。保留欄位寫 0，讀取端遇到非 0 就拒絕。

### 3.1 `MLI1`（App → Core，不含任何標籤）

固定標頭 56 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u8[4]` | `magic` | `"MLI1"` |
| 4 | `u16` | `version` | `1` |
| 6 | `u16` | `header_size` | `56` |
| 8 | `u32` | `byte_len` | 全長 = 56 + 12 × `slot_count` |
| 12 | `u16` | `slot_count` | 1…128 |
| 14 | `u16` | `slot_size` | `12` |
| 16 | `f32` | `view_w` | 鍵盤 view 寬（pt） |
| 20 | `f32` | `avail_h` | 系統實給的可用高（pt）；首次 resolve 時等於 App 要求的高 |
| 24 | `f32` | `scale` | 螢幕倍率（1–4） |
| 28 | `f32` | `text_scale` | 按鍵字級倍率（0.5–3.0；量化成按鍵規則的 `k.text_step`）。候選字跟著它，除非 `MLC1` 請求帶了自己的 `text_scale`（§3.3）。iOS 送按鍵的字級：「最小」的按鍵停在「較小」0.85，候選字的 0.72 走 `MLC1`；Android 送 keyTextSize。低於 1 只縮候選字，狀態字停在 0.85；驗證矩陣跑 1 與 2.2 |
| 32 | `f32` | `height_pref` | 使用者高度偏好倍率（0.8–1.4，依 D1） |
| 36 | `f32` | `safe_left` | 安全區左內縮 |
| 40 | `f32` | `safe_right` | 安全區右內縮 |
| 44 | `f32` | `safe_bottom` | 安全區下內縮 |
| 48 | `u16` | `page_id` | §2.4 |
| 50 | `u8` | `idiom` | 0 phone、1 landscape、2 widePhone、3 pad、4 float |
| 51 | `u8` | `deck_plan` | 0 預設、1 split、2 merged（寬螢幕使用者選擇） |
| 52 | `u8` | `rows` | 這頁的列數（1–8） |
| 53 | `u8` | `base_rows` | 高度基準列數（1–8） |
| 54 | `u8` | `reference_columns` | 基準鍵寬的欄數（1–16） |
| 55 | `u8` | `flags` | bit0 敏感欄位（Core 回預設版面）、bit1 顯示米米莫、bit2 顯示莫莫；bit3、bit4 只有工坊用（§11）：bit3 強制走宣告式退路、bit4 強制整份退回 grid＋line；bit5–6（C3 加入）使用者的玻璃形狀：0 主題自己的、1 膠囊、2 波浪、3 雲，解版面時 rim 與繪製用同一個形狀（同 `MKDBuildInput.glass_shape_override`）；其餘 0 |

槽位記錄 12 B（緊接標頭，順序 = 輸入法的邏輯列優先順序 = 讀屏順序）：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u8` | `row` | 0…`rows`−1 |
| 1 | `u8` | `col` | 0…31 |
| 2 | `u8` | `role` | 0 character、1 utility、2 accent、3 space（同 `MKDKeyMetric.role`） |
| 3 | `u8` | `class` | 0 一般、1 space、2 return、3 delete、4 shift、5 lang、6 page、7 emoji、8 punct |
| 4 | `u8` | `flags` | bit0 required、bit1 enabled、bit2 has_menu |
| 5 | `u8` | `align` | 這一列的排法（C3 加入，App 的 `RowSpec.alignment`）：0 由 Core 判斷（有彈性鍵 `units = 0` 就 justified，否則 centered）、1 centered、2 justified、3 splitEdges；同一列各槽必須相同 |
| 6 | `u16` | `reserved` | 0 |
| 8 | `f32` | `units` | 預設寬（基準鍵寬的倍數，0.25–12） |

`half`、`edge` 由 `col` 與該列的槽位數推導，不傳。

### 3.2 `MLY1`（Core → App）

固定標頭 408 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u8[4]` | `magic` | `"MLY1"` |
| 4 | `u16` | `version` | `1` |
| 6 | `u16` | `header_size` | `408` |
| 8 | `u32` | `byte_len` | 全長 |
| 12 | `u16` | `key_count` | 等於 `MLI1.slot_count` |
| 14 | `u16` | `key_size` | `76` |
| 16 | `u64` | `layout_id` | 快取鍵的雜湊；0 不合法 |
| 24 | `u8` | `hit_mode` | 0 tile、1 poly（§4） |
| 25 | `u8` | `flags` | bit0 用了宣告式退路（W）、bit1 整份退回 grid＋line（W）、bit2 貓暫時收起（W）、bit3 高度已縮 |
| 26 | `u8` | `row_count` | 1…8 |
| 27 | `u8` | `reserved` | 0 |
| 28 | `f32` | `wanted_h` | 主題要的高 |
| 32 | `f32` | `min_h` | 縮到底的高；低於它整份退回 |
| 36 | `f32[4]` | `deck` | x, y, w, h |
| 52 | `f32[4]` | `bar` | x, y, w, h（候選列框；`MLC1` 的座標原點） |
| 68 | `f32[4]` | `glass_band` | 玻璃內容帶 |
| 84 | `f32[4]` | `touchable` | 可觸控區（Android 浮動模式的 TOUCHABLE_INSETS_REGION；分桶的範圍） |
| 100 | `f32[8]` | `row_centers` | 每列中心 y（字景用，取代 `glyph_horizon`）；未用的列寫 0 |
| 132 | `MLYBox` | `chevron` | 展開鈕（40 B） |
| 172 | `MLYBox[4]` | `idle` | 閒置列項目，索引 = 0 mark、1 status、2 undo、3 toggle（各 40 B） |
| 332 | `MLYCat[2]` | `cats` | 索引 0 米米莫、1 莫莫（各 20 B） |
| 372 | `u32` | `off_polys` | 多邊形表 |
| 376 | `u32` | `poly_count` | ≤ `key_count` + 8 |
| 380 | `u32` | `off_verts` | 頂點表 |
| 384 | `u32` | `vert_count` | |
| 388 | `u32` | `off_buckets` | 分桶表（32 筆） |
| 392 | `u32` | `off_bucket_keys` | 分桶鍵列表 |
| 396 | `u32` | `bucket_key_count` | |
| 400 | `u32` | `off_styles` | 樣式表 |
| 404 | `u32` | `style_count` | |

`MLYBox`（40 B，展開鈕與閒置項目共用）：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `f32` | `cx` | 中心 |
| 4 | `f32` | `cy` | |
| 8 | `f32` | `w` | 未旋轉的寬 |
| 12 | `f32` | `h` | 未旋轉的高 |
| 16 | `f32` | `angle` | 繞 (cx, cy) 順時針弧度 |
| 20 | `f32` | `hit_l` | 本地命中矩形（相對中心、未旋轉；l < 0 < r，t < 0 < b） |
| 24 | `f32` | `hit_t` | |
| 28 | `f32` | `hit_r` | |
| 32 | `f32` | `hit_b` | |
| 36 | `u8` | `shape` | `ShapeKind` 0…7 |
| 37 | `u8` | `flags` | bit0 present、bit1 enabled |
| 38 | `u16` | `style` | 樣式表索引；`0xFFFF` = 主題預設 |

`MLYCat`（20 B）：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `f32` | `cx` | 畫布中心（MDL1 `CAT` 的 cx） |
| 4 | `f32` | `cy` | |
| 8 | `f32` | `size` | 畫布高（MDL1 `CAT` 的 size） |
| 12 | `f32` | `angle` | |
| 16 | `u8` | `anchor` | 0 bar、1 key、2 cell、3 free |
| 17 | `u8` | `flags` | bit0 shown、bit1 flipX、bit2 縮到 70% |
| 18 | `u16` | `anchor_index` | key 槽位或 cell 索引；bar/free 寫 0 |

鍵記錄 76 B（從 `header_size` 開始，順序 = 槽位順序）：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `f32` | `cx` | 中心（已折進 pivot） |
| 4 | `f32` | `cy` | |
| 8 | `f32` | `w` | 繪製框寬（未旋轉） |
| 12 | `f32` | `h` | 繪製框高 |
| 16 | `f32` | `angle` | 繞 (cx, cy) 順時針弧度，−π…π |
| 20 | `f32` | `hit_l` | 本地命中矩形（`poly = 0xFFFF` 時就是命中形狀） |
| 24 | `f32` | `hit_t` | |
| 28 | `f32` | `hit_r` | |
| 32 | `f32` | `hit_b` | |
| 36 | `f32` | `aabb_x` | 旋轉後命中區的螢幕 AABB（讀屏 frame、髒區） |
| 40 | `f32` | `aabb_y` | |
| 44 | `f32` | `aabb_w` | |
| 48 | `f32` | `aabb_h` | |
| 52 | `f32` | `balloon_x` | 氣泡錨點（本地上緣中點換到螢幕，已夾在 view 內） |
| 56 | `f32` | `balloon_y` | |
| 60 | `f32` | `shape_param` | 圓角等參數（`ShapeKind` 的 `param`） |
| 64 | `u8` | `shape` | `ShapeKind` 0…7；`0x80` = 自訂路徑（外形在 `LAYO`，命中在 `poly`） |
| 65 | `u8` | `pop_dir` | 長按選單方向：0 上、1 下、2 左、3 右（螢幕方向） |
| 66 | `u8` | `legend_mode` | 0 upright、1 follow |
| 67 | `u8` | `flags` | bit0 enabled、bit1 required、bit2 balloon follow、bit3 被更高 z 的鍵蓋住一部分（W-LAY-016；讀屏與工坊用） |
| 68 | `u16` | `style` | 樣式表索引；`0xFFFF` = 主題預設 |
| 70 | `u16` | `slot` | `MLI1` 槽位索引（等於記錄索引；寫出來給讀屏與除錯對照） |
| 72 | `u16` | `poly` | 命中多邊形索引；`0xFFFF` = 用本地命中矩形 |
| 74 | `u16` | `z` | 繪製與命中的上下順序 |

尾段：
- 多邊形表：每筆 4 B，`u16 first_vertex`、`u16 vertex_count`（3…64）。頂點表每筆 8 B，`f32 x, y`，本地座標（相對中心、未旋轉）。多邊形必須是簡單多邊形（不自交），凹的可以；路徑在 Core 以 0.25 pt 容差攤平。
- 分桶：`touchable` 切成 8 欄 × 4 列，桶索引 = `row × 8 + col`。每桶 4 B：`u16 start`、`u16 count`，指進分桶鍵列表（`u16` 鍵索引，依 z 由高到低、同 z 依槽位由大到小）。一顆鍵的命中 AABB 外擴 8 pt 後碰到的桶都要列它。列表補 0 到 4 位元組對齊。
- 樣式表：每筆 8 B，`u16 fill_tok`、`u16 ink_tok`、`u16 legend_q8`（256 = 1.0）、`u16 style_flags`（bit0 畫底板）。色票索引指向 `MODL` 的色票表，`0xFFFF` = 預設。主機不讀樣式表；它在這裡是為了讓 `mkd_build_thm` 與驗證器用同一份位元組。
- 沒有命中位圖。

### 3.3 `MLC1`（候選格）

請求（App → Core），標頭 24 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u8[4]` | `magic` | `"MLC1"` |
| 4 | `u16` | `version` | `1` |
| 6 | `u16` | `header_size` | `24` |
| 8 | `u32` | `byte_len` | 24 + 8 × `cell_count` |
| 12 | `u16` | `cell_count` | 0…512 |
| 14 | `u16` | `cell_size` | `8` |
| 16 | `u8` | `kind` | `0` = 請求 |
| 17 | `u8` | `surface` | 0 候選列、1 展開候選面板 |
| 18 | `u16` | `reserved` | 0 |
| 20 | `f32` | `text_scale` | 候選字自己的字級倍率（0.5–3.0），只改這一層的 `label_pt` 和格寬，不動 `MLY1`、按鍵 frame 和 `k.text_step`。0 = 跟 `MLI1.text_scale`（沒送這個值的舊 host 行為不變）；其他值拒收 |

請求格 8 B：`u8 kind`（0 cand、1 pred、2 mark、3 undo、4 status、5 slip、6 calc）、`u8 flags`（bit0 selected、bit1 japanese、bit2 continuation、bit3 emoji、bit4 pinned）、`u16 reserved`、`f32 natural_em`（字寬 ÷ 字級：App 用 regular 與 medium 的較大值量，再除以量測字級，所以和 Core 選的 `label_pt` 無關）。

結果（Core → App），標頭 80 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u8[4]` | `magic` | `"MLC1"` |
| 4 | `u16` | `version` | `1` |
| 6 | `u16` | `header_size` | `80` |
| 8 | `u32` | `byte_len` | |
| 12 | `u16` | `cell_count` | 等於請求 |
| 14 | `u16` | `cell_size` | `48` |
| 16 | `u8` | `kind` | `1` = 結果 |
| 17 | `u8` | `track_kind` | 0 line、1 arc、2 column、3 float、4 path |
| 18 | `u8` | `scroll_axis` | 0 不捲、1 x、2 y、3 s（沿軌道弧長） |
| 19 | `u8` | `flags` | bit0 wrap 2、bit1 宣告式退路、bit2 退回 line |
| 20 | `f32` | `content_w` | 捲動內容寬 |
| 24 | `f32` | `content_h` | 捲動內容高 |
| 28 | `f32` | `track_len` | 軌道總弧長 |
| 32 | `u64` | `cells_id` | 0 不合法 |
| 40 | `u64` | `layout_id` | 解這份候選時用的版面 |
| 48 | `u32` | `off_segments` | 軌道段表 |
| 52 | `u32` | `seg_count` | 1…16 |
| 56 | `u32` | `off_polys` | |
| 60 | `u32` | `poly_count` | |
| 64 | `u32` | `off_verts` | |
| 68 | `u32` | `vert_count` | |
| 72 | `u32` | `off_styles` | |
| 76 | `u32` | `style_count` | |

結果格 48 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `f32` | `cx` | 捲動量 0 時的中心，候選列座標（原點 = `MLY1.bar` 左上） |
| 4 | `f32` | `cy` | |
| 8 | `f32` | `w` | |
| 12 | `f32` | `h` | |
| 16 | `f32` | `angle` | 捲動量 0 時的角度（切線角＋`rot`） |
| 20 | `f32` | `s0` | 沿軌道的起點弧長 |
| 24 | `f32` | `s1` | 終點弧長 |
| 28 | `f32` | `text_max_w` | 可放字的最大寬（App 依此做中間省略） |
| 32 | `f32` | `label_pt` | 字級 |
| 36 | `f32` | `hit_out` | 命中區相對繪製框的外擴（≥ 0） |
| 40 | `u8` | `shape` | `ShapeKind` 0…7；`0x80` 自訂路徑 |
| 41 | `u8` | `flags` | bit0 pinned（不捲）、bit1 selected、bit2 隨切線轉（只在 `scroll_axis` 為 s 時有意義；沒設的格捲動時角度不變） |
| 42 | `u16` | `style` | |
| 44 | `u16` | `poly` | `0xFFFF` = 用框外擴 `hit_out` 的矩形 |
| 46 | `u16` | `src` | 請求格的索引 |

軌道段 36 B：`f32 p0x, p0y, p1x, p1y, p2x, p2y, p3x, p3y`（三次貝茲，候選列座標）＋`f32 s_end`（到這段結尾的累積弧長；Core 以每段 64 等分弦長加總計算，三端不必重算）。line、column、float 也寫成一段直線貝茲。多邊形、頂點、樣式表同 `MLY1`。

捲動量 σ 時的位置：`scroll_axis` 為 x／y 時平移；為 s 時位置與角度沿軌道移動，**一律呼叫 `mkd_layout_cell_at`**，App 不自己實作軌道數學。pinned 格不動。捲出軌道兩端（弧長 < 0 或 > `track_len`）的格子沒有位置：`mkd_layout_cell_at` 回傳 `w = h = 0` 的框，App 不畫，`mkd_layout_hit` 也不會命中；命中時 pinned 格先於流動格。軌道短於 120 pt 時 `mkd_layout_cells` 回 E-LAY-006。

## 4. 命中（`mkd_layout_hit` 與 App 共讀同一份資料）

- **tile**（全部 `angle = 0`、沒有 `place`、沒有 path、由格線排出）：點 p 落在 `[aabb_x, aabb_x+aabb_w) × [aabb_y, aabb_y+aabb_h)` 的鍵（tile 模式不重疊；這時 AABB 就是命中矩形，Core 寫入時保證 `f32` 下 `aabb_x+aabb_w` 與右鄰的 `aabb_x` 逐位元相等，上下同理，所以接縫沒有縫隙也不重疊。不用 `cx+hit_l`：中心離邊很遠的鍵（空白鍵）在 `f32` 下不一定湊得出同一條接縫）。App 照舊把 frame 與 hit 填進 KeyTouchGridSoA，`resolveDown` 的救援、讓位、hysteresis、slop 一行不改。
- **poly**：
  1. p 不在 `touchable` 內 → 無。
  2. 取桶 `col = clamp(floor((p.x − tx) / tw × 8), 0, 7)`、`row = clamp(floor((p.y − ty) / th × 4), 0, 3)`。
  3. 依桶內順序（z 高到低）逐鍵：`q = R(−angle) · (p − (cx, cy))`；有 `poly` 用偶奇交叉數判斷（邊界採半開規則：`(yi > q.y) != (yj > q.y)`），沒有就判本地矩形。第一個命中者勝。這一步就是 D4 的「扣除」：`MLY1` 存每顆鍵原本的命中形狀，被更高 z 蓋住的部分在這裡自然輸給上層，所以不必寫出帶洞的多邊形。
  4. 都不中：桶內鍵中，p 到命中形狀的距離（本地座標，邊界最短距離）≤ 8 pt 的最近者；同距離取槽位小的。
  5. 再沒有 → 無。
- 全部用 `f32`，運算順序照上面寫的；最多 128 鍵，微秒級。
- 停用鍵救援、topTouchExtension、滑動 hysteresis、release slop 在兩種模式都照舊；poly 模式關掉 gutter 讓位。
- 一致性測試：比照 CANVAS T-14，在 0.5 pt 量化點上確認 `mkd_layout_hit` 與 App 結果相同。

## 5. 讀屏
- 元素順序 = 槽位順序，不隨 deck 改變。
- iOS：子類別化 `UIAccessibilityElement`，覆寫 `accessibilityPath`、`accessibilityActivationPoint` 的 getter，在讀取當下用 `UIAccessibility.convertToScreenCoordinates(_:in:)` 從容器座標換算（升起動畫、iPad 浮動、版面改變都不用重算）。路徑 = 旋轉後的命中多邊形或矩形；`accessibilityFrame` 用 `aabb_*`（container 座標）。
- Android：`getVirtualViewAt` 查 `mkd_layout_hit`；bounds 用 `aabb_*`。
- 候選格的框用 `mkd_layout_cell_at` 扣掉捲動量；展開鈕與閒置項目用 `MLYBox`。
- 不用 MDL1 的 `A11Y` op。按鍵字級倍率放在 `MLI1.text_scale`，候選字可另外放在 `MLC1.text_scale`；驗證矩陣用 2.2 再跑一次。

## 6. 手勢
- 位移先轉 −`angle` 到鍵的本地座標再判方向（聲調上滑、刪除上滑）。
- 空白鍵游標取本地 x 軸上的投影。
- 氣泡預設正立，`balloon: follow` 才跟著轉；錨點是 `balloon_x/y`。長按替代字條和語言選單的位置由 `pop_dir` 與錨點決定；長按選單的外觀由 MDL1 `POPOVER_STYLE` 決定，字元、順序、數量歸 App。

## 7. 候選格流動
- 依邏輯順序沿弧長 s 排列，格寬 = clamp(`natural_em × label_pt` + 2·pad, min, max)。
- 角度 = 切線角 + `rot`（`tangent` = 只用切線角）。
- `wrap 2` 只能用在 line 軌道（E-LAY-006）。
- 捲動只沿 s 平移，不重排；選中不移動任何格；pinned 格不捲。
- 只在候選內容改變時呼叫 `mkd_layout_cells`；捲動量只傳給 build，只弄髒 region 1。slip（UIPasteControl）疊在對應格上，位置取 `mkd_layout_cell_at`。

## 8. 驗證器（只在主 app：匯入、存檔、AI 產出時）
- 方法：0.5 pt 光柵，支援凹多邊形。
- 矩陣：`MLI1` 全部頁面 × 寬度 × 字級 1／2.2 × 候選樣本 0／1／8／64（含超長與日文），最後壓到 `min_h` 再跑一次。寬度：phone 320／375／393／402／440、landscape、widePhone split、pad 744／1032／1376、浮動 320、Android 360／411 dp。

| 碼 | 規則 |
| --- | --- |
| E-LAY-001 | 槽位數不符或缺必要鍵（主題不能增刪鍵） |
| E-LAY-002 | z 相同的兩鍵命中區重疊 > 0.5 pt（z 不同看 W-LAY-016） |
| E-LAY-003 | 鍵超出 view，或離邊緣 < 2 pt |
| E-LAY-004 | 在鍵的本地座標量命中形狀的內接矩形：字元鍵 ≥ 28×36 pt、空白鍵寬 ≥ 96 pt、return 與 delete ≥ 36 pt；繪製框 ≥ 22×26 pt |
| E-LAY-005 | 鍵區內任一點離最近命中區 ≤ 8 pt；每個必要鍵的命中區內含 24 pt 正方形 |
| E-LAY-006 | 候選格重疊、超出 bar、軌道短於 120 pt、`wrap 2` 用在非 line 軌道；展開鈕與閒置項目命中 ≥ 34×34 |
| E-LAY-007 | 候選格沿 s 的位置不隨邏輯順序單調，或選中格被移位 |
| E-LAY-008 | 出現 NaN 或無限值（角度不再限 0） |
| E-LAY-009 | MDL1 op 預算不夠畫完所有鍵（取代 builder 的靜默 `continue`） |
| E-LAY-014 | 貓壓到鍵或候選格的命中區，或超出 view |
| E-LAY-SYNTAX | `layout {}` 區塊語法錯誤（`LayoutSpec::parse`），帶來源檔行號；編譯 THM 時回 `ThmCompileError::Layout`，FFI 回 `ERR_THEME_LINE`。暫用名稱，C0 可改成編號碼 |
| E-LAY-015 | 高度超出 80–140%、`min ≤ N ≤ max` 不成立，或 `height` 寫在 `for …` 區塊裡（§2.5） |
| W-LAY-010 | 鄰接關係偏離 QWERTY（糾錯仍可用，但 C4c 前以標準鍵位估） |
| W-LAY-011 | 閱讀順序和畫面順序差異大 |
| W-LAY-012 | 換頁時高度跳動 |
| W-LAY-013 | `legend: follow` 且 \|angle\| > 35° |
| W-LAY-016 | 疊層（D4）：兩鍵 z 不同且畫面重疊。下層的有效命中區 = 自己的命中形狀扣掉所有更高 z 鍵的命中形狀（就是 §4 第 3 步的結果），下層設鍵 `flags` bit3。扣掉之後的有效命中區仍要過 E-LAY-004、E-LAY-005，量法同樣是 0.5 pt 光柵。工坊原型裡的「W・疊層」就是這一條 |

## 9. 退回、繪製、糾錯、高度
- **退回**：執行期違規（不在矩陣內的尺寸）時先用主題的宣告式規則（`flags` bit0）；仍不行才整份改成 `deck: grid`＋`bar: line`（bit1），保留配色與鍵帽，只記一次 W。`mkd_layout_resolve` 在這兩種情況都回 0，不回錯誤，鍵盤絕不留白。
- **繪製**：每顆鍵包在 `PUSH XFORM … POP` 裡，依 z 排序。`ANIM_KEY` 和 `KEY_FX` 在本地座標運作。髒區用 `aabb_*` 加 pad。`emit_popup` 的 y 要夾在 view 內（x 已經夾）。
- **糾錯**：每次 resolve 後 App 用 `mp_set_key_centres` 送出實際鍵心；旋轉鍵的高斯共變異跟著轉；鄰鍵彈簧依中位鍵寬換算。預設版面的打字準確率不能下降（C4c）。
- **高度**：系統少給高度超過 0.25 s 就用實得高度再 resolve：依序縮列距、縮鍵高（最低 30 pt）、貓縮到 70%；最後一步才暫時收起貓並設 bit2，高度恢復後立刻回來。低於 `min_h` 才退回。各型態高度與夾範圍見 §2.5。

## 10. 快取與生命週期
- Core 每個 `MKDThm` 留一個 LRU：目前頁加下一頁共 2 份 `MLY1`、2 份 `MLC1`。快取鍵：`THM` 內容雜湊、`MLI1` 全部位元組、高度偏好、字級。`layout_id`／`cells_id` 是這個鍵的 64 位元雜湊。
- id 被淘汰後再用，回 `MKD_E_STALE_ID`，App 重新 resolve 一次。
- 這兩個 LRU 經 `mkd_release_bakes` 釋放（C2 接上，見 C0-gaps）。

## 11. 工坊用的資料（只在主 app 與網站）
工坊（S0 的 `studio_*`）要的東西都從這些凍結的資料拿，不再新增擴充套件讀的格式：

| 工坊要的 | 從哪裡拿 |
| --- | --- |
| 鍵與候選格的 PartRef（種類、槽位或格號、z、角色與類別） | `MLY1` 鍵記錄的 `slot`、`z`、`flags` bit3；`MLC1` 結果格的 `src`；`MLYBox`／`MLYCat` 的固定索引；角色與類別來自 `MLI1` 槽位 |
| 其他部位（deck、bar、氣泡、選單、作者的圖層）與它們的 z | `MPM1` 部位對照表（MDL1.md §13.5），由 `mkd_build_thm_studio` 跟 MDL1 一起產生，不進重播串流 |
| 部位 ⇄ 原始碼位置 | 編譯器在主 app 行程內給（`studio/ownership.rs`）；`MPM1` 的 `(kind, index)` 是兩邊共用的鍵。`THM` 不存原始碼位置 |
| 成本分層 | `MPM1` 每筆的 `layer` 與 op 範圍；op 數與位元組依層加總。燃料、粒子、著色器的用量由編譯器回報 |
| 預覽的降級參數 | 舊版重播器：`MKDBuildInput.replay_max_version`；沒有完整取用：`MKDBuildInput.studio_flags` bit0；敏感欄位：`MKDBuildInput.flags` bit4；版面退回：`MLI1.flags` bit3／bit4 |

擴充套件寫的 `MLI1.flags` bit3／bit4、`replay_max_version`、`studio_flags` 一律是 0。

## 12. C4a 的實作決定（`layout/spec.rs`、`layout/engine.rs`）
語法本身見 §2；下面是 §2 沒寫死、C4a 實作時定下來的行為，工作室與驗證器照這些做。
- **宣告式解析**：`LayoutSpec::parse` 吃 `layout {` 與 `}` 之間的文字（`;` 或換行分隔；`for <型態> { … }` 限定頁型態；`//` 註解）。`height` 寫在 `for` 區塊裡不是語法錯誤，而是 `Heights.in_for_block`，由 E-LAY-015 擋。語言前端（C4l）已接：編譯時取出 `layout {}` 區塊文字，寫進 `LAYO` schema 1，開啟 THM 時重新解析。
- **型態對應**：`for zhuyin`＝頁 0x0001–0x0003；`keypad`＝0x0004；`numpad`＝0x0005；`symbols`＝0x0010–0x001F；`pad`／`landscape`／`float`＝idiom。
- **擺法**：`grid` 沿用 App 的列排法再套 `pitch`／`stagger`／`key` 規則；`split` 把每列槽位前半（ceil(n/2)）放左半、其餘放右半，左右各自排，`tilt` 繞各半的中心轉；`arc` 每列在半徑 `R − 列序×列距` 的圓弧上，相鄰鍵以弦長（不是弧長）等距，鍵與弧相切，列扇開超過 `sweep` 時整列等比例縮緊，鍵寬最大 `√(8·r·列距/2)`（平板鍵貼在緊弧上會鼓出去）；`hex` 奇數列錯半個鍵距；`keypad` 每格等寬，不看槽位的 units。
- **放進 view**：疊加 stagger、nudge、hex 錯位、弧端之後若超出左右邊界，整頁 x 與寬度等比例縮進去，不動高度。
- **命中**：直線擺法的每列首尾鍵、首尾列向外延伸到鍵區邊緣（同 tile 的「不留死角」）；其餘外擴半個 `gap`；`shape path` 與 `hit: path` 的多邊形至多 64 個頂點，超過就等距取點。有 `place`、`path`、`arc`、`hex` 的頁沒有「鍵區任一點離命中區 ≤ 8 pt」的意義，E-LAY-005 的遠點檢查不看那些頁（`Layout.domain`）；每鍵的可達性（最大正方形）仍檢查。
- **`bar:`**：`line h` 改玻璃高；`float p%` 玻璃寬度為可用寬（view 扣掉左右安全區）的 p%、置中（`x`／`y`／`h` 見 §14.4）；`arc r sweep` 軌道為圓弧（以 ≤90° 的三次貝茲拼，弦長必須放得進 view，否則縮 sweep）；`column left|right w` 把候選列移成鍵區旁的直條，鍵區寬度扣掉它，格子沿直條往下疊、往 y 捲；`path` 取至多 16 段。這是 Core 的解；兩個鍵盤今天只畫 `line` 與 `float`（§14.6）。
- **格子**：沿軌道弧長 `s` 依序排，間距 `gap`（預設 4）、內距 `pad`（預設 9）；弧與路徑軌道的格子角度＝切線角＋`rot`（`cell: tangent` 或預設），線與直條只用 `rot`；`cells: wrap 2` 只在 line 軌道，兩格一組共用 `s`、上下兩行；`cell n=K: place` 的第 K 格（1 起算）固定在指定位置、不捲；捲動量對弧與路徑是沿 `s` 平移（`scroll_axis` 3），線是 x（1），直條與展開面板是 y（2）。
- **展開面板（`surface = 1`）**：格子鋪滿鍵區的矩形，閱讀順序，每格寬度依文字、最寬到面板寬，排不下換行，列高 44 pt，往 y 捲。
- **貓與閒置項目**：`cat X: place` 以 view 座標放（`anchor = 3`）；`anchor key=r.c` 放在該鍵上緣、`cell=n` 與 `bar start|end|top` 放在玻璃上；`idle X: place` 與 `idle X: <形狀> <大小>`（排在玻璃起點）。E-LAY-014（貓壓到鍵的命中區，或 `place` 的貓超出 view）由 `check::validate` 檢查；貓與候選格的重疊尚未檢查。這些座位只有 `mkd_build_thm` 會畫；兩個鍵盤今天畫使用者主題不經它，座位與閒置項目規則都不照做（§14.6）。

## 13. C4b 的實作決定（`layout/keysfn.rs`、`layout/matrix.rs`、`layout/compile.rs`）
§2.3、§2.5、§8 沒寫死、C4b 實作時定下來的行為。

### 13.1 `layout keys(k)` 的語言
- **語句**：`let`／`var`（可再指定）、`if … { } else { }`、`for i in a..b { }`、輸出行；每行以換行或 `;` 結束。宣告 `breakpoints 360 400 440`（至多 6 個、遞增）與 `param name in a..b = 預設`（至多 12 個）只能寫在最前面。
- **型別**：數字、帶單位的長度（`pt`／`u`／`row`／`%`）、布林、列舉（role、class、half、edge、idiom）。長度只和同單位的長度相加或比較；長度可以乘或除以數字，同單位的兩個長度相除是數字。列舉成員是裸字（`k.class == space`），裸字只在比較裡有意義。內建：`min`、`max`、`clamp`、`abs`、`floor`、`select(條件, a, b)`。
- **輸入 `k`**：`row col role class half edge idiom page text_step bp`。`half = right` 當 `2·col ≥ 該列槽位數`；`edge` 是 first（col 0）、last（最後一欄）、none。**讀不到標籤或字元。**`text_step` 把 `text_scale` 量化成 0…6：`[1.0, 1.15, 1.3, 1.5, 1.75, 2.2, 3.0]` 中不超過它的最高一級（2.2 剛好是第 5 級）。`bp` 是已到達的斷點個數。
- **輸出**：`place: x, y, w, h [rot d] [pivot a, b] [z n]`（四個值是長度，用逗號分隔）、`size: w, h`、`nudge: dx, dy`、`span: n`、`shape: rect | rrect r | squircle r | pill | circle | hex | ticket`、`legend: 0…1`、`fill: @token`、`ink: @token`。同一行最後一次執行的值生效。**每鍵的 `hit` 與 `balloon` 還不能由函式輸出**（求解器的 `KeyRule` 沒有這兩個欄位，頁面只有一條規則）；寫了報 `E-NAM-002`。
- **合併順序**：函式的輸出放在 `layout {}` 規則和 `place slot=…` 之前，後面的規則蓋過它（§2.3）。

### 13.2 上限與錯誤碼
函式的診斷用語言目錄的碼（LAY 家族另放在 `LayoutCode`，因為 `diag/code.rs` 歸編譯器、由冒煙測試對照 LANGUAGE.md §12.3）。
| 情況 | 碼 |
| --- | --- |
| 原始碼 > 16 KiB | E-LIM-001 |
| 區塊深 > 16、運算式深 > 32 | E-LIM-003 |
| 斷點 > 6、param > 12、變數 > 64 | E-LIM-004 |
| 迴圈上限沒有靜態界、單一迴圈 > 4096 次 | E-BND-001、E-BND-002 |
| 單次求值的靜態燃料界 > 200 000（另有執行期計量） | E-BUD-001 |
| 一個主題的燃料合計 > 20 000 000 | E-BUD-001 |
| 展開表編碼後 > 256 KiB | E-BUD-005 |
| `param` 的值不在 `in a..b`、預設不在範圍 | E-SLT-001 |
| 單位未知、運算式型別不合、條件不是布林、列舉成員不在集合 | E-LEX-003、E-TYP-001/002/003/004/006 |
| 未知名稱、未知欄位、重複宣告、給 `let` 賦值 | E-NAM-001、E-NAM-002、E-NAM-003、E-MUT-001 |
| 求值得到無限、NaN，或 `rot`／`z`／`legend` 超出範圍 | E-LAY-008 |
`layout {}` 裡鍵盤不認得的一行（未知的行、選擇器、值，或超出範圍的數字）是 `E-KDL-001`（§2.2）。

### 13.3 展開與表
`KeysFn::expand` 只列舉函式讀到的輸入欄位（`reads()`）的組合：讀 `class` 與 `edge` 的函式，不管有多少頁、鍵、寬度，只算 class × edge 的組合。結果去重後存成 `KeysTable`（`KFN1` 位元組，`LayoutTheme.keys`，進 `layout_id` 的指紋）。解算時 `rules_for(MLI1)` 依每個槽位的輸入查表，轉成 `slot=r.c` 的規則；表裡沒有的頁（App 新加的頁）不產生規則，由宣告式規則解。`LAYO` 區段的容器與讀取歸 C2／C3。

### 13.4 驗證矩陣（`matrix::run`）
- **範圍**：頁面 × 寬度 × 字級 1／2.2 × 候選樣本 0／1／8／64（含超長與日文）× 壓到 `min_h` 再跑一次。`Matrix::full()` 是 §8 的完整清單，`Matrix::quick()` 每種 idiom 一個寬度。
- **基準線**：每個案例只報「同一頁、同高度規則、空的 `layout {}`」沒有的問題。理由：App 自己的橫向格線就不滿足 E-LAY-004 的 36 pt，求解器在大字級時的候選格也會重疊；那些不是主題的責任。
- **E-LAY-001**：解出的鍵數不等於槽位、順序不對，或主題的 `slot=r.c` 在所有頁都不存在。
- **E-LAY-006**：在 bar 上的格子互相重疊、離開 bar（沿軌道以外的方向）、軌道短於 120 pt、`cells: wrap 2` 在非 line 的 bar、展開鈕或閒置項目的命中 < 34 × 34。起點在軌道之外的格子是捲動內容，不檢查。
- **E-LAY-007**：格子沿弧長的位置不隨邏輯順序，或選另一格移動了任何格。
- **E-LAY-008**：頁面或格子的線格式裡有不是有限值的數，或違反 `MLY1` 的規則（例如命中矩形不含鍵心）。鍵盤對這種頁面顯示格線（`LAYOUT_GRID_FALLBACK`），`resolve_strict` 回錯誤。
- **E-LAY-009**：鍵數 × 每鍵的 op 成本 > 鍵盤繪製清單的 op 預算（65 535 − 8 192）。每鍵的成本由鍵帽疊層決定，呼叫端給（預設 24）。
- **W-LAY-010**：字元鍵超過十分之一的三個最近鄰居與空版面不同。**W-LAY-011**：超過 15 % 的槽位對的畫面順序與閱讀順序相反。**W-LAY-012**：同一型態、同一 `base_rows` 的頁在同一寬度的高度不同。**W-LAY-013**：`legend: follow` 的鍵轉超過 35°。
- **還沒涵蓋的部分**：E-LAY-014 只檢查貓與鍵、貓出 view；貓與候選格的重疊還沒檢查。

### 13.5 各型態高度（D1）
`resolve` 的 `wanted_h`／`min_h` 就是 §2.5 的算式；`HeightForm` 由 `MLI1` 推導（頁 0x0004 是九宮格，0x0005 的數字頁是 `ime`）。E-LAY-015 在 `compile` 檢查 `layout {}` 的高度規則。測試涵蓋：同一輸入法各頁同高（含注音的五列基準）、各型態用自己的規則、結果在 80–140 % 內（含使用者偏好極端值）、`height_pref` 超出 0.8–1.4 是 App 的錯。

## 14. I1b／A1b：以宿主格子為底（2026-12-09）
宿主切換到版面解時加的三件事。設計理由見 iOS `docs/I1B-A1B-PLAN.md`。

### 14.1 `MLI1.flags` bit7：host grid 表
- bit7 設了，槽位記錄之後接一張表：表頭 32 B（`f32 deck[4]` 鍵區 x, y, w, h；`f32 glass[4]` 候選欄玻璃），每槽 32 B（`f32 frame[4]` 宿主畫的鍵框；`f32 hit[4]` 宿主的觸控框），都是 view 座標。`byte_len = 56 + 12·n + 32 + 32·n`。旗標和長度必須一致，否則 `MKD_E_LAYOUT_INPUT`。每個矩形要有限、寬高 > 0，觸控框要含鍵框中心。解析後 `flags` 不留 bit7（由 `LayoutInput.host` 表示）。
- 只用在 `deck: grid`（預設）的頁；`split`／`arc`／`hex`／`keypad` 照 §12 自己排。
- 鍵：起點就是宿主的鍵框。沒被 `key … size/nudge`、`place` 碰到的鍵，框與命中都是宿主的（逐位元）；碰到的鍵命中 = 繪製框外擴 3 pt。`u` = 最常見的字元鍵寬（量化到 0.01 pt，平手取小），`row` = 同一組鍵最常見的高；沒有字元鍵的頁用全部鍵。`span` 不作用（寬度是宿主的）；`pitch:`（gap／row／margin／top／bottom）也不作用（間距是宿主滑桿的）。`size`／`nudge`／`place` 照寫的畫，不做 §12 的「超出 view 就整頁縮」。
- `stagger`：每列整列（鍵框與宿主的觸控框一起）橫移 `值 × u`。移完若有鍵超出「鍵區與宿主最外側鍵框」的範圍，整份格子沿 x 用同一個映射等比例壓窄（鍵框與觸控框同一個映射）。沒寫 `stagger` 時一個位元都不動。
- 退回：有 host grid 時，凡是會退回內建格線的情況（`flags` bit0 敏感欄位、bit4 工坊格線、主題不受信任、解出來不能上線）都改回傳**宿主自己的格子**：每顆鍵就是宿主的鍵框與觸控框，angle 0、z 0、沒有輪廓。`MLY1.flags` bit1 的意義不變（非敏感欄位的退回才設），所以宿主看不看 bit1，畫出來的鍵都一樣。
- 高度：`wanted_h = min_h = deck.y + deck.h`；主題的 `height:` 不作用（宿主的鍵高設定是唯一真相）。
- 候選欄：基準玻璃與候選區高度是宿主的；`bar:` 規則在它上面解。`column` 把宿主鍵框沿 x 等比例壓進剩下的寬度（命中框同比例）；兩個鍵盤今天不畫直條（§14.6）。鍵區的 y 永遠是宿主的。
- `row_centers` = 各列宿主鍵框中心 y 的平均。

### 14.2 `slot=` 規則只到它所在的頁：`for page <id> { … }`
- 文法：`for page <id> { … }`，`<id>` 是 §2.4 登記的頁 id（`0`–`5`、`0x10`–`0x1F`、`0x20`、`0x21`、`0x80`–`0xBF`），十進位或 `0x` 十六進位都可以；表外的 id 是編譯錯誤。區塊裡的規則只套在 `MLI1.page_id` 完全相等的那一頁，和 `for <型態>` 一樣疊在頂層規則上（依原始碼順序），也一樣不能巢狀、不能寫 `height`。
- 這個區塊也是新工坊格式的標記：工坊移動、縮放、旋轉的鍵，一律寫進它編輯那一頁的 `for page` 區塊（字母頁 = `for page 0`，九宮格 = `for page 0x0004`）。
- 頂層、以 `slot=r.c` 選鍵的 `key` 與 `place` 規則**一律不套用**，有沒有 host grid 都一樣（2026-12-09 起；之前沒有 host grid 時還套在 page 0x0000–0x0003）：那是舊工坊依 Core 自己的格子寫的，單位對不上宿主的格子，也不知道寫在哪一頁，Core 不猜。這和 §14.3 的部位查詢一致：宿主不解、鍵盤不動的鍵，Core 自己的解（THM 預覽、內建格線）也不動。宿主在工坊裡把它們遷移成 `for page` 區塊。用 role／class／row／col／edge／half 選的規則、`for page`／`for zhuyin|keypad|symbols|…` 區塊裡的 `slot=` 規則照舊。
- 哪個 `for page` 區塊生效只看 `MLI1.page_id`：Core 不能從槽位認出是哪一頁。所以 THM 建置（`mkd_build_thm` 畫的是宿主先 resolve 的那份 `MLI1`）也要給**畫的那一頁的真 id**，和鍵盤自己解那一頁時同一份 `MLI1`（含 host grid 表）；一律送 0 的話，`for page 0` 的規則會套到別頁同一個 r.c 的鍵上。
- `layout keys(k)` 的輸出（§13.3）每頁各自展開，不受影響。

### 14.3 部位查詢與繪製轉角
- `mkd_thm_layout_parts(h, *out)`（JNI `mkdThmLayoutParts`）說的是**在 host grid 上**實際會動的部位：bit0 鍵（`grid` 以外的 deck、不為 0 的 stagger、shape、`hit:`、會改大小／位移／形狀／字級的 `key` 規則、`place`、版型函式）、bit1 候選欄（`bar:`、`chevron:`）、bit2 候選格（`cells:`、`cell …`）、bit3 貓與閒置項目。不算的：`height:`、`pitch:`、`span`、沒有轉角時的 `legend:`／`balloon:`、頂層的 `slot=` 規則（§14.2），以及舊的 `metrics`／`row`／`marks` 行。所以只有舊工坊頂層 `slot=` 規則的主題回 0：宿主完全不解版面，等工坊遷移。
- 繪製：`LayoutState.key_turns`（與 keys 平行：angle、z、legend follow）。鍵依 (z, 槽位) 畫，每顆繞自己中心轉；`legend: upright` 時字與圖示保持水平，並以字自己的錨點為軸（雕刻鍵的字在鍵面中心，不在鍵中心），所以字跟著轉過去的鍵面走。開放鍵（`keycap { legend: bits N }`）同樣依 z 畫、底板與空白鍵的線跟著轉；點陣字、提示與選單點一律保持水平（點陣只有水平時完整，剪字也在螢幕格線上），各自放在轉過去的位置。`.meow` 路徑由 `MKDLayoutState.key_turns`／`candidate_turns`（NULL = 沒有）或 JNI 平面緩衝表頭 byte 54 bit0 的尾段帶進來；`mkd_build_thm` 從 MLY1 自己填。全部 angle 0 且 z 0 時不帶，位元組與未解的頁相同。

### 14.4 候選欄與首詞的位置、大小、形狀（工坊，2026-12-09）
- **`bar: float W% [x X%] [y Y%] [h H%]`**：浮動玻璃。參考範圍是**候選帶**：橫向 = 可用寬（view 寬扣掉 `safe_left`、`safe_right`，原點在 `safe_left`），縱向 = 鍵盤上緣到鍵區上緣（有 host grid 時 = `MLI1` host 表的 `deck.y`；沒有時 = Core 自己的候選區高）。`W` 10–100（同 §12，最寬到可用寬減 8 pt·s）；`x` 0–100 = 玻璃左緣；`y` 0–100 = 玻璃上緣；`h` 10–100 = 玻璃高。每個屬性最多寫一次。沒寫 `x` = 置中；沒寫 `y`／`h` = 宿主玻璃的上緣與高。解的時候玻璃一律夾在候選帶裡（`h` 至少 8 pt；`x`、`y` 讓玻璃不出帶），所以鍵區永遠不動。
- **`cell n=1: place X% Y% W% H%`**：首詞（第 1 個請求格）固定在玻璃上。`%` 相對 `MLY1.bar`（解出來的玻璃）：`x`／`w` 是玻璃寬、`y`／`h` 是玻璃高，原點在玻璃左上（§3.3 候選列座標）。固定格不捲；其餘格照原本的流排，第 1 格原本的位置留空（§12「格子」）。命中 = 框外擴 `hit_out`（`gap / 2`），固定格先於流動格。
- **`cell <選擇器>: <形狀>`**：格子的形狀依選擇器逐格決定，同一格吃最後一條選中它的規則（`first` = 第 1 格、`n=K`、`selected`、`odd` = 第 1、3、5… 格，寫了幾個條件就要全部成立）；沒有規則選中的格維持 `rrect`（`ShapeKind 1`）。`MLC1` 結果格只帶 `shape`，不帶圓角半徑：`pill`、`circle`、`rrect r` 都寫成 1，宿主把 1 畫成膠囊，0 畫成直角。
- **短軌**：候選軌短於 120 pt（`track::MIN_LEN`；窄的 view 把 `arc` 或 `float` 玻璃壓短）時，格子改照直條排（`track_kind 0`），驗證器仍報 E-LAY-006；但 `cell n=K: place`（玻璃座標）與 `cell <選擇器>: <形狀>` 不看軌的長度，照樣作用。直線玻璃（`line`、`float`）的軌長 = `gw − 52·s − 4`（chevron `cat`／`end`／`start`，預設 `cat`）或 `gw − 24·s`（`none`／`top`）；`gw` = 玻璃寬（`W% × 可用寬`，最多可用寬 − 8·s），`s` = 手機與浮動 `clamp(可用寬 / 393, 0.9, 1.15)`、橫向 1、寬手機 1.10、iPad 1.15。所以軌滿 120 pt 要 `gw ≥ 124 + 52·s`（預設 chevron），即 `W ≥ 100 × (124 + 52·s) / 可用寬`：320 pt 53.4 %、360 pt 47.7 %、375 pt 46.3 %、390 pt 45.0 %、430 pt 42.1 %。
- **展開鍵跟著解出來的玻璃**：宿主取解出的玻璃時，展開鍵移到玻璃尾端（兩個 App 的 `CandidateRegionLayout.withGlass`），候選列與狀態字也只排到它左邊。宿主用自己的版面建置（`MKDLayoutState`、JNI 平面緩衝）時沒有 `geometry`，Core 單看玻璃的框分不出它是不是解出來的，所以由宿主送展開鍵的中心（`MKDLayoutState.chevron_x/y`；JNI 表頭 64..72，第 2 版起；現在是第 3 版：byte 54 bit2 必填，表頭 76 B，見 MDL1.md 的 layout ABI revision 3），Core 的 chevron 畫在那裡（2026-12-11 以前畫在莫莫下巴下，蓋住「注音 · 繁體」的尾巴）。
- 工坊（iOS 先，Android 照做）只寫這三種：`bar: float …`（四個值都寫，數字最多兩位小數）、`cell n=1: place …`（四個 `%`，不寫 `rot`）、`cell first: rect`（膠囊是預設，回膠囊就刪掉這行）。都寫在 `layout {}` 頂層（候選欄不分頁）。

### 14.5 舊版 Core 讀到新寫法：`//@mew`（2026-12-09）
- 已出貨的 Core（iOS 1.6.0 釘的 `b45c95b`，與 `3293f33`，兩者的 `layout {}` 解析相同）遇到它不認得的行，`mkd_thm_compile` 會讓**整個主題編譯失敗**（`ThmCompileError::Layout`）；打開新版 Core 編好的 THM 時則把 `LAYO` 整段丟掉（所有版型規則都不套用，主題照開）；`.meow` 直接繪製不讀版型，不受影響。逐行：
  - `for page <id> { … }`：解析錯誤（「`page 0` is not a form」）→ 整個主題編譯失敗。
  - `bar: float W% x … y … h …`：解析錯誤（「`x` is left over」）→ 整個主題編譯失敗；只寫 `bar: float W%` 舊版接受（置中）。
  - `cell n=K: place …`、`cell first: rect`：舊版接受並套用（意思相同）。
  - 頂層 `key slot=r.c: …`／`place slot=r.c: …`：舊版接受並套用在**每一頁**（新版一律不套用，§14.2）。
- 相容寫法：`//@mew ` 開頭的行，新版 Core 把 `//@mew ` 之後當成規則（等於沒有這個前綴；可以跨行，每行都要有前綴），舊版只看到註解。「開頭」指這一行在 `//@mew ` 之前只有空格或 tab（也可以都沒有）；`//@mew ` 前面有其他內容（例如 `bar: float 70% //@mew bar: …`）時它只是普通註解，該行之後的文字全部不讀。只有完全相符的 `//@mew `（含一個空格）有效；`//@mewx`、`// @mew` 都只是註解。新版 Core 與兩個 App 的工坊用同一條規則。
- 工坊寫舊版不認得的規則時一律加前綴，舊版能接受的照常寫，例如：

```mew
layout {
  bar: float 70%
  //@mew bar: float 70% x 10% y 5% h 80%
  cell n=1: place 5% 10% 20% 80%
  cell first: rect
  //@mew for page 0 { place slot=0.0: 30% 30% 16% 22% rot 20 z 1 }
}
```
  舊版：主題照常編譯，候選欄是置中的 70 % 浮動玻璃，首詞釘住、直角，鍵不動；新版：與不加前綴的寫法逐位元相同（同一個 `LayoutSpec`）。
- 標準樣本：`crates/meowpuut-kdl/tests/fixtures/compat/new-studio-save.meow`（`//@mew bar:`、`//@mew for page 0 { … }` 內一個 `place` 與一個隱藏鍵 `key slot=0.3: legend 0 fill #00000000 ink #00000000`，加上照常寫的 `bar: float 70%`、`cell n=1: place …`、`cell first: rect`）。兩個 App 的工坊存檔要與它同一種寫法。`scripts/compat-old-core.sh [rev …]`（預設 `b45c95b 3293f33 HEAD`）在暫時的 `git worktree` 裡經 C ABI 驗證：沒有主網格的舊版 Core 編得過、每個鍵與刪掉 `//@mew` 行的同一主題逐欄相同、每個鍵在自己的中心被 `mkd_layout_hit` 打到；有主網格的 Core 只在第 0 頁套用那些規則，其餘鍵都在主程式給的框上，每個鍵同樣在中心被打到。

### 14.6 鍵盤今天照做的版型規則（2026-12-11）
§2 的文法、§12 的解與 `MLY1`／`MLC1` 是 Core 解得出的全部；兩個 App 的鍵盤畫使用者主題時只取其中一部分。下表是 iOS 1.6.2、Android Prism 26A046 的鍵盤（`mkd_thm_layout_parts` 的位元見 §14.3）：

| 規則 | 鍵盤 | 沒照做時畫的是 |
|---|---|---|
| 鍵（bit0：`place`、`key …`、`shape`、`hit:`、`stagger`、版型函式） | 照做：宿主以 host grid 解（`mkd_layout_resolve`），動到的鍵畫 Core 的框與命中 | — |
| `bar: line`、`bar: float …`（bit1） | 照做：宿主取解出的玻璃（`MLY1.bar`） | — |
| `cell …`（bit2） | 只在軌道是 line 或 float 時，而且宿主只向 Core 問第 1 格（`MLC1` 請求一格）：取它的框、角度、命中外擴與形狀 | — |
| `bar: arc`、`bar: column`、`bar: path` | **不照做**：`MLC1.track_kind` 是 1、2、4 時宿主整個候選欄（玻璃與第 1 格）維持自己的 | 宿主的直線玻璃。`column` 不畫直條；只寫 `bar:` 的主題，鍵也不為它壓窄（鍵只為 bit0 的規則而動） |
| `cat 米米莫: …`、`cat 莫莫: …`（`place`／`anchor`，bit3） | **不照做** | 主題 `cats:` 的坐法（趴坐、貼邊、自由位；HOSTS.md `cats:`），`mkd_built_cats` 不會回 seat 3 |
| `idle …`（bit3） | **不照做** | 宿主自己的閒置列 |

- 為什麼貓的座位不照做：座位由 `LayoutState.cats` 帶進建置，只有 `mkd_build_thm`（A1b：先 `mkd_layout_resolve`，再從同一份解建置）會填它（`builder/geometry.rs` `layout_state`，只填 `layout.cat_ruled` 為真的貓）。其他建置的輸入是 `MKDLayoutState`（C，`meowpuut-ffi` `kdl.rs` `layout_in`）或 JNI 平面緩衝（`kdl_jni.rs` `decode_layout_le`），兩者都沒有座位欄位，`cats` 一律是 `[None; 2]`。鍵盤今天畫使用者主題都走後者：iOS 用 `mkd_build_from_meow`／`mkd_build_from_meow_images`（只有 `thmLive` 開關打開，預設關，才在主題沒有圖片、頁面不是由宿主格子解出時走 `mkd_build_thm`）；Android 用 `mkdBuildThmFromLayoutState`、`mkdBuildFromMeow`／`mkdBuildFromMeowImages`（`mkdBuildThm` 只用在內建皮膚、而且要開除錯偏好）。內建皮膚沒有 `cat` 或 `bar: arc|column|path` 規則。
- 預覽可能和鍵盤不同：iOS 的預覽與衣櫃靜態圖（`KEYBOARD_PREVIEW`）在同樣條件下走 `mkd_build_thm`，所以會畫版面座位；同一個主題裝進鍵盤後貓回到 `cats:` 的坐法。
- 工坊可以問：`layout_unhonoured`（工坊 JSON，C `mkd_studio_request`、Android `NativeEngine.mkdStudioRequest`，草稿上也行）用編譯同一個版型解析器（`layout/spec.rs`，`meowpuut_kdl::layout::honoured`）列出上表**不照做**的列：`{"what":"bar","kind":"arc|column|path"}`、`{"what":"cat","cat":"米米莫|莫莫","kind":"place|anchor"}`、`{"what":"idle","item":"mark|status|undo|toggle"}`，各帶 `scope`（頂層 `null`，否則 `for` 區塊的型態，如 `{"form":"zhuyin"}`、`{"form":"page","page":3}`；App 用自己的繁簡中文說，不把來源的字給使用者看）。`line`／`float`、`cell …`、鍵的規則不列。這張表改了，這個查詢要一起改。
- 編譯不提示：寫了這些規則，主題照常編譯，Core 不發任何 W-／E- 診斷。工坊顯示的診斷來自 `mpl_import_theme`（`meowpuut-theme-import`），它不解析 `layout {}`（版型解析在 `meowpuut-kdl`，而 `meowpuut-kdl` 依賴 `meowpuut-theme-import`）；`mkd_thm_compile` 只在編譯失敗時回診斷；E-LAY-014（貓的座位）只在 `check::validate` 裡，用在網站工坊與矩陣檢查（`studio::arrange_page`、`studio::matrix_issues`），兩個 App 的工坊不呼叫。
- 要讓鍵盤照做：貓的座位要等鍵盤改走 `mkd_build_thm`（A1b 的切換）；`arc`／`column`／`path` 要等宿主的候選欄能畫非直線的玻璃與直條。兩者都沒有排定日期；在那之前，工坊不寫這些規則，文件與提示也不能說它們在鍵盤上有效。
