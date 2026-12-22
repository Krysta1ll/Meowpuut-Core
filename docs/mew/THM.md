# THM1 主題資料包（THM）

狀態：規範，C0 凍結（2026-12-06）。容器、區段目錄和主機會直接讀的區段（`HINT`、`FEEL`、`ASST`、`FONT`、`SHDR`、`DIAG`）逐位元組凍結；`MODL`、`LAYO`、`PRMS` 只有 Core 讀，這裡凍結它們的外框與相容規則，內容格式由 C2（`MODL`、`PRMS`）與 C3／C4a（`LAYO`）定，定案後補進本文件。
相關：[LAYOUT.md](LAYOUT.md)、[MDL1.md](MDL1.md)、[HOSTS.md](HOSTS.md) §5、`meowpuut.h` 的 `MEOWPUUT_MEW_V2_DRAFT` 區塊。

## 1. 角色

```
sources/<id>.meow ＋ params
  →（主 app，背景執行緒）mkd_thm_compile：前端、安全與對比閘門、版型函式求值、驗證矩陣
  → THM1（App Group，檔名帶內容雜湊，原子安裝）
  →（擴充套件）mkd_thm_open：主機 mmap，Core 只借用位元組並驗證
  → mkd_layout_resolve（版面改變時）→ mkd_build_thm（版面、候選、env 改變時）→ MDL1
```

- THM 是 Mew 原始碼的**可重建衍生物**；唯一真相是原始碼。
- 相容用**格式版本**判斷，不綁 Core 建置：Core 建置雜湊只寫進 `DIAG`。
- 擴充套件不重新編譯主題。有 `view` 的主題，主 app 預先把 view 畫進一組 box（§5.7）；擴充套件命中就直接用，只有沒編到的 box 求值一次，`draw.field` 的 view 依時脈求值。其餘的主題程式擴充套件都不跑。

## 2. 共通規則
- little-endian；`f32` 為 IEEE-754；保留欄位寫 0，讀取端遇到非 0 就拒絕。
- 區段起點 16 位元組對齊（`FONT` 字圖集頁可以直接當紋理上傳）；區段之間的空隙填 0。
- 所有區段必須落在 `byte_len` 內，彼此不重疊，依目錄順序遞增。
- 每個區段內部的固定標頭以 `u32 struct_size` 開頭；讀取端只接受它認得的大小（同一個區段版本內是常數）。
- `mkd_thm_open` 驗證整份（標頭、目錄、雜湊、每個主機可見區段的結構）後才回傳 handle；之後主機透過 `mkd_thm_section` 拿到的指標都已驗證過，可以直接當 C 結構讀。

## 3. 檔頭（56 B）

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u8[4]` | `magic` | `"THM1"` |
| 4 | `u16` | `format_version` | `1`（容器與目錄的格式） |
| 6 | `u16` | `header_size` | `56` |
| 8 | `u32` | `byte_len` | 檔案全長 |
| 12 | `u16` | `section_count` | 1…16 |
| 14 | `u16` | `dir_entry_size` | `16` |
| 16 | `u8[32]` | `content_hash` | SHA-256，範圍是 `[header_size, byte_len)`（目錄＋全部區段） |
| 48 | `u32` | `flags` | bit0 內建皮膚、bit1 含靜態快照（`MODL` 內）；其餘 0 |
| 52 | `u32` | `reserved` | 0 |

目錄緊接檔頭，每筆 16 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u8[4]` | `tag` | 區段名（ASCII，如 `"HINT"`） |
| 4 | `u16` | `version` | 區段版本 |
| 6 | `u16` | `flags` | bit0 required |
| 8 | `u32` | `offset` | 從檔案開頭，16 對齊 |
| 12 | `u32` | `len` | 區段長度 |

同一個 tag 最多出現一次。

## 4. 相容規則（N−1）
- 讀取端支援每個區段的**目前版本 N 與前一版 N−1**。C2 附舊 THM fixture 讀取測試。
- required 區段：tag 不認得，或版本不在 {N, N−1} → `MKD_E_THM_VERSION`；擴充套件改用靜態快照（`SNAP` 區段的 MDL1 v2 清單，主題配色畫在預設格線上；`mkd_thm_snapshot` 只驗容器就能讀，§5.7），再不行退內建預設。
- optional 區段：tag 不認得就忽略；認得但版本不在 {N, N−1} 也忽略（功能缺席，不退整份）。`ASST` 讀不懂時只丟 `ASST`：`FEEL` 照讀，只是音效沒有素材表可查（主機也讀不到）。
- `format_version` 不認得 → `MKD_E_THM_FORMAT`，同上退路。
- App 更新後，主 app 第一次啟動時在背景重編所有已安裝主題，所以正常情況下擴充套件只會遇到版本 N。
- 內容雜湊不符 → `MKD_E_THM_FORMAT`，不使用該檔（與今天完整性不符的行為相同：退回預設皮膚）。

## 5. 區段

| tag | 版本 | required | 誰讀 | 內容 |
| --- | --- | --- | --- | --- |
| `MODL` | 1 | 是 | Core | 烘好的 ThemeModel：亮暗配色、env 與 `palette_index` 0–5 的 pick 表、色票表、靜態 view 的 MDL1 片段（依 box 預編） |
| `LAYO` | 1 | 是 | Core | 版型：宣告式規則、版型函式展開結果、路徑表；去重後 ≤ 256 KiB |
| `HINT` | 1 | 是 | Core＋主機 | §5.1 |
| `FEEL` | 1 | 否 | 主機 | §5.2 |
| `ASST` | 1 | 否（有素材時必有） | 主機 | §5.3 |
| `FONT` | 1 | 否 | 主機 | §5.4 |
| `SHDR` | 1 | 否 | 主機 | §5.5 |
| `PRMS` | 1 | 否 | 主 app（經 Core API） | 參數定義：型別 num／enum／bool／color、分組；≤ 32 個 |
| `SNAP` | 1 | 否 | 主機 | §5.7：靜態快照（MDL1 ≤ v2，亮暗各一份），固定位置、版本固定，其他區段讀不懂時仍可讀 |
| `DIAG` | 1 | 否 | 主 app | §5.6 |

Core 內部區段（`MODL`、`LAYO`、`PRMS`）的外框：`u32 struct_size`、`u32 schema`（內部格式編號），其後由 Core 自行定義。主機**不得**解析它們。

### 5.1 `HINT`（32 B）

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u32` | `struct_size` | `32` |
| 4 | `u8` | `motion` | 0 event（反應有 horizon，過了停在最後一幀，0 Hz）、1 live（依 `rate_hz` 常駐重繪）；由編譯器推導 |
| 5 | `u8` | `rate_hz` | live 的更新率：0 = 面板更新率、30、60；event 時寫 0 |
| 6 | `u16` | `field_clock_hz` | 字景 `draw.field` 的重建時脈（12）；0 = 不需要時脈，view 只烘一次 |
| 8 | `u16[8]` | `height_q8` | 各模式高度倍率 × 256（0 = 沿用基底；非 0 時夾在 205–358，即 0.8–1.4）。索引：0 letters、1 zhuyin、2 keypad、3 symbols、4 numpad、5 pad、6 landscape、7 float |
| 24 | `u32` | `env_axes` | 主題讀到的 env 軸位元集：bit0 daypart、1 season、2 weather、3 temp、4 battery、5 charging、6 festival、7 mode、8 field_kind；主機只對這些軸排「下一個邊界」計時器；`charging`／`mode`／`field_kind` 三軸只在 `MKDEnv.known` 對應位元（bit0／1／2）設了時才配 pick，見 FEEL-ENV.md §3 |
| 28 | `u32` | `reserved` | 0 |

### 5.2 `FEEL`（音效與觸感）

標頭 16 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u32` | `struct_size` | `16` |
| 4 | `u8` | `sound_count` | ≤ 20 |
| 5 | `u8` | `haptic_count` | ≤ 8 |
| 6 | `u8` | `cue_count` | ≤ 64 |
| 7 | `u8` | `flags` | 0 |
| 8 | `u32` | `off_sounds` | 從區段開頭 |
| 12 | `u32` | `off_haptics` | 從區段開頭 |

cue 表緊接標頭，每筆 8 B：`u8 event`（MDL1 Trigger：2 anyKey…8 modeChange，見 MDL1.md §3.6）、`u8 role`（0…3；`0xFF` 任何）、`u8 sound`（索引；`0xFF` 無）、`u8 haptic`（索引；`0xFF` 無）、`u8 volume`（0…255）、`u8 pitch`（0 固定、1 宿主五聲音階對應）、`u16 reserved`。同 (event, role) 先列先用。cue **只依事件種類與鍵角色**，不接 energy、wpm、hit、亂數（CANVAS §5.6 的聲學論點）。

音效表每筆 8 B：`u16 asset`（`ASST` 索引，kind 必須是 sound）、`u16 reserved`、`f32 gain`（0–1，混音後仍受 −12 dBFS 限幅）。

觸感表：每個圖樣 `u8 seg_count`（1…16）、`u8 reserved[3]`，接 `seg_count` × 20 B 段（`f32 at`、`u8 kind`（0 tap、1 buzz）、`u8 reserved[3]`、`f32 strength`、`f32 sharp`、`f32 dur`），與 `MBC1` `fx_table` 的 `HapticPattern` 記錄相同（`LANGUAGE.md` §16.3）。每個圖樣 ≤ 2 s；按鍵用的 ≤ 100 ms。

### 5.3 `ASST`（素材參照）

標頭 8 B：`u32 struct_size`（8）、`u16 count`（≤ 48）、`u16 entry_size`（44）。

每筆 44 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u8` | `kind` | 0 image（`motionBg` 的 `rest` 幀由編譯解成一張 kind 0 的 image，`sha256` 是 `host::pixel_id`；減少動態時畫它）、1 sound、2 font（原始字型檔，只在主 app 用）、3 motionBg（動畫素材 `gif`／`webp`，主機串流解碼，最多同時常駐 2 幀；`w_px`／`h_px` 是單幀，長邊 ≤ 480；`MDL1.md` §3.8） |
| 1 | `u8` | `slot` | image：MDL1 圖片槽位 0…19；其他 0 |
| 2 | `u16` | `flags` | 0 |
| 4 | `u32` | `byte_len` | 檔案大小 |
| 8 | `u16` | `w_px` | image／motionBg 的寬；其他 0 |
| 10 | `u16` | `h_px` | |
| 12 | `u8[32]` | `sha256` | 內容雜湊；檔案在 `assets/<sha256>.<ext>` |

素材不放在 THM 裡；THM 只放參照。

工作台改的素材要寫進程式，鍵盤才畫得出來：`theme.json` 的 `assets.motionBg`／`spaceMark`／`leftEnd`／`rightEnd` 只有檔名，程式要的是內容雜湊和像素大小（`surface` 的 `motionBg: img:<sha256> gif scrim 25% px W H`、`spaceMark: img:<sha256> size W H px w h`）。所以重綁時由主機把每個檔案的雜湊和大小交給 Core（C：`mpl_rebind_theme_meow8_media`；Android：`ThemeNative.rebindMeow8Media`；工作台 JSON：`rebind_theme` 的 `media`，格式都是 `{"<檔名>": {"sha256": "<64 hex>", "px": [w, h]}}`），Core 依 `theme.json` 寫這四行：`theme.json` 有的就寫、沒有的就從程式拿掉；同一個動態背景檔保留程式原本的 `rest`／`fps`／`delta`。`theme.json` 點到的檔案主機沒給，重綁不成立並說是哪個檔。不帶 `media` 的舊入口不寫這四行，程式裡原有的照留。沒變的行留在原位、原樣。

重綁只改這次編輯改到的行（2026-12-12 起）：Core 拿三份來比——原本的程式、原本的程式轉成 `theme.json` 再轉回來的樣子、編輯後的 `theme.json` 轉出來的樣子；後兩份不同的行才寫進原本的程式（照語法樹的位置替換、刪除，區塊沒有的鍵加在區塊尾端，主題沒有的區塊只在編輯需要時加）。其他行、註解、沒改到的 `${…}` 與產生器、`theme.json` 表達不了的值（`glass: flat`、像素底上的 `font: serif`）和原本的寫法（寫在 `surface` 的 `cats:`）都原樣留著；要改的行也只換改到的那一段：同一行裡 `theme.json` 沒有欄位的字（`keys:` 的 `pressed`、`style:` 的 `blur`、`cats: perched pixel` 的畫風）和沒改到的 `${…}` 都留著。只寫了 `palette light` 的主題，改其中一個色調會把另一個色調寫成自己的區塊，免得跟著變。`theme.json` 沒變就回原本的程式，一個位元組都不差。來源沒寫、值是跟著別行走的（沒有 `pill:` 時候選高亮就是 `accent`），改了那一行就把它原本的值補成自己的一行。合併後讀回來和編輯不一致的區塊（例如一行同時設了別行也設的欄位），那個區塊才整個照轉出來的寫（1.6.2 以前每次都這樣）。

分享（`.meow` 檔、MPT3 碼、分享面板）不帶媒體檔：先用工坊 op `share_source` 拿掉這四行再送，收方匯入時再用 `received_source` 拿掉自己沒有檔案的行（STUDIO-FFI.md），才編得出整個程式。靜態快照（`SNAP`，MDL1 v2）不畫圖片：`IMAGE_DEF`／`IMAGE` 是 v3，跟 `motionBg` 一樣留給即時清單。

### 5.4 `FONT`（主題 SDF 字圖集，MDL1 `GLYPH_RUN atlas_id = 2`）

標頭 24 B：

| 偏移 | 型別 | 名稱 | 意義 |
| --- | --- | --- | --- |
| 0 | `u32` | `struct_size` | `24` |
| 4 | `u16` | `page_count` | 1…2 |
| 6 | `u16` | `page_px` | `512`（每頁 512 × 512 R8 = 256 KiB） |
| 8 | `u32` | `glyph_count` | ≤ 4096 |
| 12 | `u8` | `format` | 0 = R8 SDF |
| 13 | `u8` | `sdf_range_px` | 距離場半徑（像素） |
| 14 | `u16` | `em_px` | 烘焙字級（像素） |
| 16 | `u32` | `off_glyphs` | 從區段開頭 |
| 20 | `u32` | `off_pages` | 從區段開頭，16 對齊 |

字形表每筆 20 B，依 `cp` 遞增排序（主機二分搜尋）：`u32 cp`、`u16 page`、`u16 u_px`、`u16 v_px`、`u8 w_px`、`u8 h_px`、`i8 x_off`、`i8 y_off`、`u16 advance_q4`（前進寬 × 16，以 `em_px` 為單位）、`u32 reserved`（偏移 16）。頁資料是 `page_count` × `page_px²` 位元組。

字形位圖的幾何（C9）：`w_px × h_px` 個 texel 放在該頁 (`u_px`, `v_px`)；位圖左緣在筆位右方 `x_off` 像素、上緣在基線上方 `y_off` 像素（皆以 `em_px` 計）。texel `v` 是到輪廓的有號距離，內為正：`(v / 255 - 0.5) * 2 * sdf_range_px` 像素。無輪廓的字（空白）`w_px = h_px = 0`，只有前進寬。字形表只含主題要用的子集（鍵盤的 ASCII、注音、聲調符號、符號頁、全形數字，加上作者指定的額外碼點）；字串裡有一個字不在表中，整段改用系統字型，不混排。

字母鍵的字樣碼點必須等於輸出碼點（不分大小寫）；功能鍵只能用封閉圖示集；讀屏標籤不變（C9）。

### 5.5 `SHDR`（著色器庫）

標頭 12 B：`u32 struct_size`（12）、`u8 fn_count`（≤ 8）、`u8 dialect_count`（3）、`u16 reserved`、`u32 off_entries`。

項目每筆 12 B（`fn_count × dialect_count` 筆）：`u16 shader_id`、`u8 dialect`（0 MSL、1 AGSL、2 GLSL ES 3.00，與 MDL1 `SHADER_DEF.flags` 相同）、`u8 kind`（16）、`u32 offset`（從區段開頭）、`u32 len`（UTF-8 位元組）。

主機在換主題時於背景執行緒用 `SHDR` 建管線。MDL1 的 `SHADER_DEF` 仍內嵌同一份原始碼（清單要能自成一體，靜態快照也要能畫），兩者位元組相同；`SHDR` 是唯一真相，清單是複本。

### 5.6 `DIAG`

標頭 8 B：`u32 struct_size`（8）、`u32 json_len`，接 UTF-8 JSON：`{"core_build": "...", "compiled_at_ms": 0, "warnings": [...], "undrawn": [...]}`。新作品的 `undrawn` 不是空的就不能安裝（M1 遷移的舊主題例外，照裝並附差異清單）。

### 5.7 `SNAP` 與 Core 內部區段的 schema（C2 定案）
- `SNAP` v1（主機可讀）：`u32 struct_size`（16）、`u32 light_len`、`u32 dark_len`、`u32 reserved`（0），接亮色清單、暗色清單（各補到 4 的倍數）。清單是 MDL1 v≤2，主題配色畫在 Core 預設格線上。它獨立於 `MODL`：`mkd_thm_open` 回 `MKD_E_THM_VERSION` 時，主機用 `mkd_thm_snapshot(thm, len, dark, &out, &out_len)`（JNI `mkdThmSnapshot`）直接讀位元組，只驗容器（格式、雜湊、目錄），不看其他區段。回 0、-1（沒有快照，用內建預設）或 `MKD_E_THM_FORMAT`。標頭 `flags` bit1 = 有 `SNAP`。
- 跨區段檢查（`mkd_thm_open` 時）：`FEEL` 每個音效的 `asset` 必須 < `ASST.count` 且該筆 `kind == 1`（sound），否則整份 `MKD_E_THM_FORMAT`；`FONT.off_glyphs` 必須 4 對齊。
- `MODL` schema 1（`crates/meowpuut-kdl/src/builder/modl.rs`）：`u32 struct_size`（16）、`u32 schema`（1）、`u32 flags`（bit0 view 用到時脈）、`u32 reserved`；接著烘好的 ThemeModel（逐欄位、固定寬度、`f32` 保留原位元，所以解出來畫的位元組和原始碼路徑相同）；接 view 區：原始碼與 params（只有帶 `view` 的主題才有）、**依 box 預編的 MDL1 片段**（每個 box 與亮暗、減少動態四種組合，相同位元組只存一份）。
  - 主 app 編譯時對固定的 box 清單（`VIEW_BOXES`：直式與橫式手機、各模式高度、iPad，加上 `ThmCompileOptions.extra_boxes`）把 view 畫好放進 MODL；總量 ≤ 256 KiB，超過的 box 數記在 DIAG `view_boxes_omitted`，已編的 box 列在 `view_boxes`。
  - 擴充套件命中 box 就直接用片段（沒有圖片綁定時），**不跑 Mew**。沒命中（未知尺寸，或有圖片綁定）才退回求值一次、依 (THM, box, 圖片) 快取，並把 box 記進回報清單（`take_view_misses`，主機交給主 app 下次編譯當 `extra_boxes`）。
  - 例外：用 `draw.field` 的 view（`flags` bit0）依時脈求值，不預編（PLAN §1）。
  - 保證的範圍：沒編到的 box 在「最近 4 個 view 快取」裡只求值一次；被擠出去後再遇到會再求值一次。回報不受快取淘汰影響：`mkd_thm_take_view_misses` 讀的是獨立的回報佇列（≤16 個 box、128 位元組），每個 box 只進一次，直到主機取走；`mkd_release_bakes` 不清它。
- `PRMS` schema 1：`u16 count`，每個參數：名稱、型別（0 num、1 bool、2 color、3 enum）、enum 成員、預設值、`in a..b`、`step`。
- `LAYO` schema 0：沒有版型規則，用 Core 預設格線。帶規則的 schema 由 C3／C4a 定。
- 內建 5 款依候選配色各預編一份（`skins/builtin/thm/<id>-<palette>.thm`，沒有 palette 參數的只有 `-0`），`MEW_WRITE_THM=1 cargo test -p meowpuut-kdl --test thm_builtin` 重產；檔案過期時同一個測試會紅。
- `tests/fixtures/thm/v1.thm` 是格式 1、各區段版本 1 的凍結檔，之後不重寫：任何區段升到版本 2，它就是讀取端必須照讀的 N−1 檔。
- 記憶體：解碼後的 MODL 只留目前主題 1 份（`thm.model`）、未預編 box 的 view 最多 4 份，都由 `mkd_release_bakes` 釋放；同一個呼叫也放掉字景的 world。

## 6. 預算
- THM 不含素材 ≤ 1 MiB（`FONT` 頁計入）。超過在編譯時報 E-BUD，指出哪一區段。
- `LAYO` ≤ 256 KiB；`SHDR` 每個函式每種方言 ≤ 8 KiB。
- 擴充套件常駐：只有 mmap 的頁和 Core 的版面 LRU（LAYOUT.md §10）；都經 `mkd_release_bakes` 釋放。

## 7. C 介面（草稿；`MEOWPUUT_MEW_V2_DRAFT`）
- 主 app：`mkd_thm_compile`、`mkd_thm_verify`。
- 擴充套件：`mkd_thm_open`（借用主機 mmap 的位元組，handle 存活期間位元組不得釋放）、`mkd_thm_close`、`mkd_thm_section`。
- handle 開啟後唯讀；`mkd_layout_*` 與 `mkd_build_thm` 可以在背景執行緒呼叫，同一個 handle 的 LRU 由 Core 內部鎖保護。
- 錯誤碼見 `meowpuut.h`：`MKD_E_STALE_ID`、`MKD_E_THM_FORMAT`、`MKD_E_THM_VERSION`、`MKD_E_STRUCT_SIZE`、`MKD_E_LAYOUT_INPUT`。
