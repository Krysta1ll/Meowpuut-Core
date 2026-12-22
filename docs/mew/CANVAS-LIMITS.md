# 鍵盤畫布上限擴充（`keyboard.canvas` · CANVAS-LIMITS）

狀態：設計，2026-12-06。對象是 `CANVAS.md`（以下 `C§n`）、`LANGUAGE.md`（`L§n`）、`MDL1.md`、`MBC1.md`。本文定案後，各條的規範文字搬回那幾份文件，本文留作理由與交接清單。數字除非標「實測」，都是估計（未驗證）。

## 0. 為什麼、範圍、原則

捏泡泡紙與字景像素版紙箱跳跳是**鍵盤隨附的小遊戲**，直接列在畫布選單，不再有開關。兩者都用 Mew 寫，撞到的上限由 Core 補，宿主不繞過。G-1 到 G-11 是做作品時碰到的十一個缺口，本文逐條給出新上限、成本與交接；各缺口的現況見 `presets/canvas/GAPS.md`。

原則（全部是硬規則）：

1. **不削弱效果**：不靠降低解析度、關動畫、少畫圖層換效能。
2. **沒有洩漏**：新增的每一塊記憶體都有擁有者與釋放時機；進出畫布 20 次常駐記憶體要回到原點。
3. **內建主題的 `MDL1`／`SNAP` 位元組不變**：所有編碼變更都是「沒用到新功能就逐位元組照舊」。`keyboard.theme` 的建置路徑不動。
4. **舊喵罐照跑**：既有 `MBC1` 模組、既有 `fx_table`、既有 sprite 表的位元組與行為不變；新欄位只在用到時寫出。
5. **安全不變量不放寬**（`L§8.6` 第 12 條）：程式仍讀不到打字、沒有數位輸出管道、燃料／記憶體／閃爍上限仍由 Rust 強制。凡是讓「能畫出的東西」變多的改動，都要說明它對 `C§5`、`C§3.3` 的影響。

鍵盤擴充套件的記憶體天花板以**178 MB**（實測，超過即被系統殺掉、退回系統鍵盤）為準，取代 `C§16.2` 那個沒有出處的 48 MB。

## 1. 總表

| # | 缺口 | 現值 | 新值 | 常駐記憶體增量 | Core | 宿主 |
| --- | --- | --- | --- | --- | --- | --- |
| G-0 | 畫布點陣圖解析度（盤點沒列，品質需要） | 384×192 兩張 | 裝置像素，最多 3× | +5.8 MiB（iPhone 3×） | 規格 | 有 |
| G-1 | 幀率 | 擴充套件夾到 30 | 照 `cart.rate`，最高 60；負載高時只丟 `view` | 0 | 規格、`time.*` 不變 | 有 |
| G-2 | 每幀預算 | 指令 384、字形 96、`view` 燃料 40k、面積 384 | 指令 1 024、字形 256、`view` 燃料 80k、面積 1 024；新批次指令 `draw.glyphRow`（字格 ≤ 2 048） | 繪圖清單 +72 KiB | 有 | 有（glyph 類裁切） |
| G-3 | sprite | ≤16×16、≤16 個、只用 `kit.*` | ≤32×32、≤32 個、≤15 色、可用固定色（`#RRGGBB[AA]`、`zj.*`） | 紋理 ≤128 KiB | 有 | 有（上傳尺寸） |
| G-4 | `draw.cat` 只有品牌貓 | — | `draw.zjCat`：字景像素貓 2 隻 × 6 姿勢 × 16 表情（+太空衣）；新姿勢用 G-3 自繪 | 0 | 有 | 無（降為 `PIXEL_BITS`） |
| G-5 | 字景素材 | 無 | `zj.*` 色票、`draw.zjStamp`、裝飾字元池（經 `draw.glyphRow`） | 0 | 有 | 無 |
| G-6 | 透鏡 | `draw.shade` 不能取樣下層 | `draw.lens`：`MDL1` v4 `LENS 0x5F` | 暫存 ≤ 0.9 MiB（重用） | 有 | 有 |
| G-7 | 合成音 | 一階低通、單振盪器、噪音固定種子、8 次／秒 | 共振濾波（低／帶／高通 + Q）、噪音層（帶通 + 衰減）、每次呼叫的種子 0–15、24 次／秒 | 快取上限不變（2 MiB） | 有 | 小（解碼新位元） |
| G-8 | 觸感 | 只有 tap／序列 | `haptic.level`：連續觸感，強度隨時可調 | 0 | 有 | 有 |
| G-9 | 觸控 | 4 指、量化 4 單位、無壓力 | 5 指、量化 1 單位、`touch.force`／`touch.hasForce` | 0 | 有 | 有 |
| G-10 | 固定步長子步 | tick = 畫面 | 不加；G-1 之後 60 Hz 邏輯足夠 | — | — | — |
| G-11 | 選單動態預覽 | 靜態海報 | 建置／匯入時烘焙的動態海報（無損動態 WebP），比照 `motionBg` 串流，常駐 ≤ 2 幀 | 選單 ≤ 0.9 MiB／格，同時最多 2 格在動 | 有 | 有 |
| 規格 | 「記憶體不足時提供主 app 播放器入口」 | 導去 App | 只顯示中性提示，不導去 App | — | 文件 | 文案 |

整體預估（iPhone、3×、進入畫布、最壞情況、作品同時用到全部新功能）：畫布點陣圖 2 × 3.2 MiB、VM ≤ 256 KiB、繪圖清單 2 × 64 KiB、sprite 紋理 ≤ 128 KiB、合成音快取 ≤ 2 MiB、透鏡暫存 ≤ 0.9 MiB，合計約 **10 MiB**。進入時仍照 `C§4.2` 先釋放字景點陣圖、Metal 底板、鍵帽圖集。離 178 MB 的距離取決於鍵盤當下的常駐量，所以進入前的餘裕檢查（`os_proc_available_memory()` ≥ 計畫用量 + 12 MiB）保留，計畫用量照本表重算。

## 2. 共通：CPU 帳本

`C§7.3` 用的直譯速度假設是每秒 2 000 萬燃料單位（未驗證）。以下都用它換算，實機數字是宿主交接的量測項目。

| 項目 | 現在（30 Hz） | 新（60 Hz、最壞） |
| --- | --- | --- |
| 每格 `tick` | 40 000 | 40 000（不變） |
| 每格 `view` | 40 000 | 80 000 |
| 每格事件 | 8 × 8 000 | 8 × 8 000（不變） |
| 每格最壞合計 | 144 000 ≈ 7.2 ms | 184 000 ≈ 9.2 ms |
| 每秒最壞 | 4.3 M ≈ 22% 單核 | 11 M ≈ 55% 單核 |

最壞情況只在程式真的把每一格的燃料用滿時發生。作品的目標是 60 Hz 下典型每格 VM ≤ 3 ms（含 `view`）、重播 ≤ 5 ms，量測在步驟 4 的宿主交接裡。VM 與重播本來就不在主執行緒（`C§12.1`）。

## 3. 各項設計

### G-0 畫布點陣圖解析度

- **現值**：`C§16.2` 的記憶體計畫寫前後兩張 384×192 RGBA（各 295 KiB）。320×160 單位的畫布在 iPhone 上約 390 pt 寬，384 px 寬的點陣圖放大約 3 倍，向量形狀、漸層、泡泡的高光會糊。
- **新值（規範）**：畫布點陣圖用**裝置像素**：寬 = 畫布在螢幕上的 pt 寬 × `min(螢幕倍率, 3)`，高同比例。像素藝術由程式用最近鄰（`sprite`、`PIXEL_BITS`、`GLYPH_RUN` 像素圖集）畫，不受影響；向量類在這個解析度下才不糊。
- **記憶體**：iPhone 6.1 吋（390 pt × 3）約 1 170×585×4 = 2.6 MiB；Pro Max（430 pt × 3）約 1 290×645×4 = 3.2 MiB。兩張共 ≤ 6.4 MiB，比現在多約 5.8 MiB。iPad 以 3× 為上限，13 吋橫向的畫布區寬約 1 376 pt，倍率 2 → 2 752×1 376×4 = 14.4 MiB × 2；**iPad 另外夾在 2 048 px 寬**（2 048×1 024×4 = 8 MiB × 2 = 16 MiB）。
- **CPU**：重播像素數變成約 9 倍。Core Graphics 的填色成本大致與覆蓋像素成正比；這是 G-1 量測的重點。
- **宿主**：iOS `MeowCanvasLayer` 的點陣圖照上式配置，`contentsScale` 設成實際倍率；Android 子 View 的 `Bitmap` 照 View 實際像素配置（同樣夾 3× 等效、寬 ≤ 2 048）。兩張緩衝在離開畫布時釋放（`C§4.4`），VM 暫停留在記憶體裡時也釋放。

### G-1 幀率：60 Hz

- **現值**：`C§12.2`：擴充套件裡 `cart.rate: 60` 被夾到 30，`time.rate` 回報 30。Core 的宿主表 `rate_max` 已經是 60（`host/table.rs`），夾限只在宿主。
- **新值（規範，取代 `C§12.2` 的頻率表與 `C§12.3` 第二段）**：
  1. 鍵盤擴充套件照宣告的 `cart.rate`（12、24、30、60）跑**邏輯**：`time.rate` 與 `time.dt` 永遠是宣告值，一次執行中不變。所以同一個喵罐在任何裝置上的模擬逐格相同，重播日誌不需要再記「實際頻率」。
  2. 宿主只調整**取 `view` 的頻率**（沿用 `C§12.3` 的「丟 `view`，不丟 tick」）：預設每格都取；最近 1 秒的「VM + 重播」p95 超過 1 格時長的 70%（60 Hz 時 11.7 ms），改成每 2 格取一次；回到 50% 以下持續 2 秒才恢復。這是負載回饋，不是固定門檻的猜測：門檻是「一格的時長」本身。
  3. 低耗電模式：`view` 頻率上限 15 Hz（同現在），邏輯照宣告值。熱狀態 serious 照 `C§14.2` 暫停。
  4. 落後超過 5 格就丟棄積壓（`C§12.3` 不變）。
- **為什麼不做 G-10 的子步**：60 Hz 的邏輯步長 16.7 ms，紙箱跳跳的重力、泡泡的形變彈簧在這個步長下都穩定（`spring` 是解析解，`L§11.2`）。子步會讓每格燃料乘上子步數，代價比收益大。G-10 關閉，作品若再撞到再開。
- **記憶體**：0。
- **CPU**：見 §2。
- **Core**：`C§12.2`、`C§13.1`、`C§16.1`、`L§17.3` 表格與 `HOSTS.md` 的 `rate` 列改文字；VM 不改（它本來就照 `env.rate` 跑）。
- **宿主**：
  - iOS：拿掉 60→30 的夾限；工作佇列用 `CADisplayLink`（`preferredFrameRateRange` 60）驅動，`view` 降頻依上面第 2 點；`Info.plist` 已有 `CADisableMinimumFrameDurationOnPhone` 的話不影響（60 不需要它）。
  - Android：`Choreographer` 驅動 tick，同樣的 `view` 降頻規則。

### G-2 每幀預算與批次指令

**數字（`C§13.1`、`L§17.3`、`host/table.rs` 的 `keyboard.canvas` 列）：**

| 項目 | 現值 | 新值 | 理由 |
| --- | --- | --- | --- |
| 繪圖指令 | 384 | 1 024 | 40 顆泡泡 × 6 層 = 240，加點網、陰影、UI；字景場景的雲、草、地景另以批次指令計 1 個 |
| 字形（`TEXT`、`TEXT_BOX`、`a11y`） | 96 | 256 | 數字字形仍 ≤ 32、`a11y` ≤ 48 |
| 字格（`draw.glyphRow`，新） | — | 2 048／view | `GLYPH_RUN` 一個指令最多 4 096，畫布取一半 |
| `view` 燃料 | 40 000 | 80 000 | 批次指令讓「畫很多」不再線性吃燃料，80k 是給動畫曲線與命中計算的餘裕 |
| 面積 | 384 單位（6 倍畫面） | 1 024 單位（16 倍畫面） | 泡泡多層半透明疊畫；面積仍擋住「全畫面大圖疊幾百層」 |
| `tick` 燃料 | 40 000 | 不變 | 60 Hz 時每秒已經加倍 |
| `MBC1` 檔案 | 48 KiB | 64 KiB | G-3 的 sprite 表最多約 18 KiB |

**新批次指令 `draw.glyphRow`：**

```
draw.glyphRow(pool: GlyphPool, x, y, n, {step: 12, size: 12, color: kit.ink, halo: #00000000, seed: 0, jitter: 0})
```

- 從**裝飾字元池**取 `n` 個字形，從 `(x, y)` 起每隔 `step` 單位排一列，降為一個 `GLYPH_RUN 0x45`（`MDL1` v1，像素圖集 `atlas_id = 1`；三個重播器都已經支援，字景就是用它畫的）。
- 字元（規範公式，`meowpuut_script::zj::row_glyph`，測試向量鎖住）：`mix32` 是 murmur3 的 32 位元收尾函式；`key` 由宿主給 VM 的亂數種子導出（`mix32(lo32 ^ hi32 ^ 0x9E3779B9)`），程式讀不到。`h_i = mix32(mix32(key ^ seed) + i)`，第 `i` 個字形是池裡第 `h_i mod 池長` 個；`j = round(jitter)` 夾在 0–4，y 加上 `(mix32(h_i ^ 0x68E31DA4) mod (2j+1)) − j`。`seed`（0–65535）讓列與列不同，但**選不了字**：一列永遠是裝飾，不是選出來的文字。
- `ZjPool`（封閉列舉）只有字景的**裝飾池**：`dust rise fall flat grass leaf wave cloud star snow window rock stem blade pixel`。**不開放**注音、拼音、平假名、片假名四個「文字池」：列舉裡根本沒有它們，VM 也把暫存器裡的池號夾進這 15 個。字池是 `meowpuut_script::zj::POOLS` 的**凍結常數表**：`ORDER` 的裝飾池去掉 `口日田回目円`，不經任何字型過濾，所以同一個喵罐在每台裝置選到同樣的字；跨 crate 測試（`meowpuut-zijing/tests/mew_zj_tables.rs`）鎖住它和 `ORDER`。宿主的像素圖集必須涵蓋表裡每個碼位。
- 計費：每個 `glyphRow` 計 1 個繪圖指令、`n` 個字格（字格預算，不吃 96→256 的字形預算）、面積 = 包圍盒（同填色類）。`n` 夾在 1–256。
- 安全：字形由程式讀不到的 `key` 決定，程式能控制池、數量、位置、顏色，控制不了是哪個字，所以拼不出字串（複查找到：若種子決定字形，`n = 1` 一次一字就能從注音符號拼出詞）。海報烘焙時 `key` 是固定的，作者理論上能為海報挑種子；海報的文字閘門 `E-SAF-003` 因此也讀 `GLYPH_RUN` 的字元（`kdl::poster::text_gate`，已實作）。`keys` 版面的裁切把 `GLYPH_RUN` 與 `PIXEL_BITS` 也算進字形類（見交接）。閃爍：`glyphRow` 的墨色與光暈色各進限制器一筆，覆蓋率按字格估。
- **記憶體**：繪圖清單緩衝上限從約 24 KiB 提高到 64 KiB（1 024 指令平均 36 B + 2 048 字格 × 12 B），VM 前後各一份 → +80 KiB。
- **CPU**：一個 `glyphRow` 的 VM 成本是一次 `DRAW`（4 燃料 + 參數），字形位置在 Rust 裡算（每字格約 30 ns，2 048 字格約 60 µs，不計燃料，上限固定）。重播：像素圖集的字形是貼圖四邊形，2 048 個約等於字景一列的量。
- **宿主**：
  - `keys` 版面的字形類裁切（`C§3.3` 第 1 條）加入 `GLYPH_RUN 0x45`、`PIXEL_BITS 0x46`。
  - 畫布的 `GLYPH_RUN` 走字景已有的像素圖集；進入畫布時若字景圖集已釋放，畫布自己載入一份（約 0.3 MiB，離開時釋放）。

### G-3 sprite：32×32、32 個、固定色

- **現值**：`L§9.4`：≤16×16、每檔 ≤16 個、7 色、調色盤只能 `kit.*`（`E-SPR-002`）。`MBC1` `ext_table` 的 sprite 記錄 `u8 w, h, colors, pad=0, palette[colors], pixels[ceil(w*h/2)]`。
- **新值（規範，取代 `L§9.4` 第 2、4 條）**：
  - 最大 32×32，每檔最多 32 個；像素值 `1`–`9` 與 `a`–`f`（共 15 色），`.` 透明。
  - 調色盤項目可以是 `kit.*` token、顏色字面量 `#RRGGBB`／`#RRGGBBAA`，或 `zj.*` 固定色（G-5）。混用可以。用了固定色的 sprite 不會跟著佈景變色——這正是字景貓要的（`K／Y／C／B／U／p` 是固定色票）。
- **編碼（`MBC1` `ext_table`，向後相容）**：sprite 記錄的第 4 個位元組（原本 `pad = 0`）改名 `flags`：
  - `flags = 0`：原格式，`palette[colors]` 是 `u8` kit token 索引（< 14），`colors` 1–7，`w, h` 1–16。舊模組逐位元組相同。
  - `flags & 1`：**寬調色盤**：`palette[colors]` 每項定長 8 位元組：`u8 kind (0 kit, 1 rgba)`、`u8 token`、`u16 pad = 0`、`u32 rgba (0xRRGGBBAA)`；`kind 0` 時 `rgba = 0`，`kind 1` 時 `token = 0`。`colors` 1–15，`w, h` 1–32。
  - 其餘位元必須是 0。編譯器只在「有固定色、或超過 16×16、或超過 7 色」時寫 `flags = 1`。
  - 表頭 `u8 sprites` 上限 32。
- **安全（QR）**：32×32 第一次讓**單一 sprite** 裝得下 QR Code（版本 1 是 21×21，版本 3 是 29×29）。所以在**每次編譯**（寬 sprite 的宿主：`keyboard.canvas`、`web.playground`）檢查每個 sprite（`meowpuut_script::qr::sprite_has_finder`，`E-SAF-004`，編譯失敗）：手機掃描器是局部二值化，固定門檻不夠，所以在調色盤相鄰亮度之間的**每一個切點**各掃一次；kit 項目分別以預設 kit、全暗、全亮解（使用者的 kit 可能讓它們變成任何顏色）；只要出現**一個**定位圖樣（列與欄都是 1:1:3:1:1）就拒絕，因為一個碼可以拆在多個 sprite 裡，每個各帶一個定位圖樣。
- **安全（閃爍）**：`SPRITE` 與 `CAT` 原本完全不進閃爍限制器（複查找到，8.0 就有的缺口）。現在 `SPRITE` 以它在目前 kit 下的平均色（含覆蓋率）、`CAT` 以品牌貓的近似平均色畫進限制器的 96×48 光柵；必須壓色的那一格，該指令在原位改寫成同大小的 `RECT`（壓過的顏色），長度不變。`SPRITE` 的包圍盒、面積與縮放上限都用 sprite 自己的邊長（`max_scale = 2·短邊 / 邊長`），16×16 以下的舊 sprite 照舊以 16 計。
- **記憶體**：宿主上傳每個 sprite 為一張紋理，最壞 32 × 32×32×4 = 128 KiB；`mpl_vm_sprite` 的單張上限 `MPL_VM_SPRITE_MAX_BYTES` 從 1 024 改成 4 096。`ext_table` 最壞 32 × (4 + 120 + 512) ≈ 20 KiB，所以 `MBC1` 檔案上限 48→64 KiB。
- **CPU**：sprite 解析在換 kit 時一次；重播仍是一張貼圖。
- **Core**：sprite 詞法層（`1`–`9`、`a`–`f`）、`E-SPR-002` 改為「調色盤項目必須是 kit token、顏色字面量或 `zj.*`」、`limits::{SPRITES, SPRITE_SIDE, SPRITE_COLORS}`、`ext_table` 編解碼、`SpriteDef::write_rgba`、`mpl_vm_sprite`、`MPL_VM_SPRITE_MAX_BYTES`、參考光柵 `set_program_sprites`。`keyboard.theme` 的 sprite（`sprite_pixels`，降為 `PIXEL_BITS`）也吃同一份宣告；**它的上限照舊 16×16、7 色、只用 kit**（`keyboard.theme` 的放寬不在本文範圍，避免動到內建主題的編碼）。
- **宿主**：接受最大 32×32 的 sprite RGBA、緩衝改 4 096 B；其他不變（宿主本來就不解析 `ext_table`）。

### G-4 字景像素貓 `draw.zjCat`

- **現值**：`draw.cat` 畫品牌貓圖組（`CAT 0x0C`，宿主的 `Mdl1CatSpriteBank`），沒有字景像素貓。
- **新指令**：

```
draw.zjCat(who: Cat, pose: ZjPose, face: ZjFace, cx, cy, {scale: 1, rot: 0, flipX: false, suit: false})
ZjPose = "walkA" | "walkB" | "sit" | "sleep" | "back" | "loaf"
ZjFace = "neutral" | "blink" | "happy" | "smug" | "wide" | "left" | "focus" | "meow" | "sparkle" | "love" | "dizzy" | "angry" | "wink" | "up" | "blep" | "yawn"
```

- 圖就是字景的米米莫（22×16）與莫莫（20×15），姿勢、表情、太空衣的組合規則照 `meowpuut-zijing` 的 `CatSpriteBuf::build`，顏色照字景固定色票。`(cx, cy)` 是圖的中心，1 個像素 = `scale` 單位。
- **降級方式**：VM 在 Rust 裡把它展開成 `PUSH`、`XFORM`（平移、旋轉、縮放、鏡像）、每個顏色一個 `PIXEL_BITS 0x46`、`POP`。`PIXEL_BITS` 是 `MDL1` v1，三個重播器都會畫，所以**宿主不用改**。一隻貓最多 13 色 → 最多 16 個指令，計入繪圖指令預算；面積 = 包圍盒。
- **新姿勢（起跳、受驚、探頭、伸爪）**：不做第一方美術。G-3 放寬後，作品用 `sprite` 加 `zj.*` 色票自己畫，和第一方的像素格完全同色、同比例。之後若要它們成為第一方資產，就加進 `meowpuut-zijing` 的姿勢表，`ZjPose` 往後追加，不影響既有編碼。
- **資料來源只有一份**：貓的像素表與固定色票從 `meowpuut-zijing/src/cats.rs` 下移到 `meowpuut-script`（`zj::art`），`meowpuut-zijing` 改成重新匯出，`CatSpriteBuf::build` 的輸出逐位元組不變（`meowpuut-script` 不能依賴 `meowpuut-zijing`，後者依賴前者）。只有 `h`（墨）、`R`（紅）兩個字元跟著字景調色盤走：選項 `ink`、`red`，預設 `zj.ink`、`zj.red`，暗色外觀由程式自己傳 `zj.inkNight`、`zj.redNight`。實際最多 10 色 → 最多 12 個指令（`zj::MAX_OPS`，測試鎖住），靜態上界按 12 計。
- **記憶體**：0（像素表是 `const`）。**CPU**：展開一隻貓約 22×16 格掃描 13 次，約 5 µs，不計燃料、上限固定。

### G-5 字景素材：色票、印章、字元池

- **`zj.*` 色票**（新命名空間，`draws`/`pure` 皆可用，不需要新能力）：

| 名稱 | 值 | 來源 |
| --- | --- | --- |
| `zj.fur` | `#2B2725` | 貓的 `K` |
| `zj.furSoft` | `#4B4440` | `k` |
| `zj.eye` | `#F3CF4B` | `Y` |
| `zj.pupil` | `#12100F` | `P` |
| `zj.nose` | `#A8857A` | `m` |
| `zj.grey` | `#8F8377` | `e` |
| `zj.cream` | `#F4E6D3` | `C` |
| `zj.creamShade` | `#E3CFB6` | `c` |
| `zj.brown` | `#5C3D2E` | `B` |
| `zj.sky` | `#8CC6EE` | `U` |
| `zj.white` | `#FFFFFF` | `W` |
| `zj.cocoa` | `#3A251B` | `n` |
| `zj.tan` | `#C9A58F` | `z` |
| `zj.pink` | `#D98F86` | `p` |
| `zj.suit` | `#F4F1E8` | `S` |
| `zj.paper`、`zj.ink`、`zj.red` | 字景 sRGB8 調色盤的亮色版 | `Palette::new(Srgb8, false, …)` |
| `zj.paperNight`、`zj.inkNight`、`zj.redNight` | 暗色版 | `Palette::new(Srgb8, true, …)` |
| `zj.green` `zj.blue` `zj.rose` `zj.gold` `zj.orange` `zj.ice` `zj.cyan` `zj.magenta` `zj.ochre` | 字景九個色相，亮色版 | `Hue::rgb(false, Srgb8)` |
| 同上加 `Night`（`zj.greenNight` …） | 暗色版 | `Hue::rgb(true, Srgb8)` |

  全部是編譯期常數（複查：跟外觀走的版本放不進 sprite 調色盤，也會多出 `Device` 快照與 ABI 編號）。程式用 `scheme(zj.ink, zj.inkNight)` 自己選。跨 crate 測試鎖住它們和字景調色盤相同。
- **`draw.zjStamp(name, cx, cy, {scale: 1, rot: 0, flipX: false, ink: zj.ink, red: zj.red, window})`**：字景的 28 個路邊／港口印章、飛鳥兩幀、停鳥、魚。印章不是單色（複查）：照字景的著色，`X` 用 `ink`、`R` 用 `red`、色相字母用字景色相、`o`（窗）用 `window`（省略或透明就不畫，等於字景亮色版；夜裡傳 `zj.gold` 點燈）。和貓一樣降為 `PUSH`、`XFORM`、每色一個 `PIXEL_BITS`、`POP`。
- **字元池**：經 G-2 的 `draw.glyphRow`。
- **場景元件（遠山、日月、雲）**：遠山用 `draw.path`、日月用圓與 `zj.*`、雲用 `glyphRow` 的 `cloud` 池。把整個字景 `draw.field` 搬進畫布 VM（每格幾萬字格、需要字景的場景引擎與圖集常駐）不在本輪：它的記憶體正是 `C§4.2` 進畫布時要釋放的那一塊。列為未決 U-2。

### G-6 透鏡 `draw.lens`

- **現值**：`draw.shade` 只有 `uv/time/accent/dark`，在擴充套件裡還是烘一次的貼圖；沒有指令能讀「已經畫好的東西」。泡泡的透鏡放大做不出來。
- **新指令**：

```
draw.lens(cx, cy, r, {mag: 1.25, edge: 0.6, tint: #FFFFFFFF})
```

- 語意（規範）：對圓心 `c`、半徑 `r` 的圓內每個像素 `p`，令 `d = |p − c| / r`、`s(d) = (1 / mag) · (1 − edge · d²) + edge · d²`，取樣點 `q = c + (p − c) · s(d)`。取樣的對象是**本清單在這個指令之前已經畫進程式圖層（`C§3.3` 第 3 層）的像素**，雙線性；結果乘上 `tint`（預乘），以 `normal` 合成。`edge = 0` 是均勻放大、`edge = 1` 時圓周上 `s = 1`，和外面無縫。圓外不變。取樣不到第 1、2 層（宿主底板、pad），所以程式畫不出「放大的鍵盤」以外的宿主內容。
- 值域：`r` 1–48 單位、`mag` 1–2、`edge` 0–1。每個 `view` 最多 64 個透鏡（超過的丟棄，`R-DRAW`）。面積 = 包圍盒 × 2（同讀目的地的混合模式，`C§8.8`）。
- **編碼**：`MDL1` **版本 4** 新增 `0x5F LENS`，`size_bytes = 32`：`+4 f32 cx, +8 f32 cy, +12 f32 r, +16 f32 mag, +20 f32 edge, +24 u32 tint, +28 u32 reserved = 0`。版本 4 定義成「讀取下層像素的指令」：原有的 `0x5E BLUR_GROUP`、`SHADER_DEF samples_deck`，加上 `LENS`。宿主實作這三者用的是同一套「把目前的目的地區域拷到暫存再處理」的機制。VM 永遠不發 `0x5E`（`E-MBC-027`）。
- **協商**：`MPLVmCart.reserved` 改名 `mdl_max`（0 = 舊宿主 = 3）。模組裡有 `LENS` 的 `DRAW` 時，`mpl_vm_create` 在 `mdl_max < 4` 回 `MPL_VM_E_UNSUPPORTED`，宿主在選單上把該作品標成「需要更新」；不會出現整張清單被拒絕的黑畫面。
- **記憶體**：暫存區最大 `2r × 2r` 裝置像素：r = 48 單位、3× 時 288×288×4 = 324 KiB；為了雙線性多讀一圈，配 0.9 MiB 上限並重用（進入畫布配、離開釋放）。
- **CPU**：64 顆、r = 12 的泡泡，3× 時每顆 72×72 ≈ 5 200 像素，合計 33 萬像素的取樣，CPU 路徑約 1–2 ms（未驗證，量測項目）。
- **閃爍限制器**：在限制器的亮度光柵上用同一個映射重取樣（光柵解析度低，成本可忽略），所以透鏡移動造成的明暗變化照常被計算。
- **宿主**：iOS Core Graphics：從畫布點陣圖拷出包圍盒區域到暫存 `CGContext`，以 `CGContext` 圓形裁切加上 `s(d)` 的網格映射畫回（或逐像素 vImage 映射）；Android：工作執行緒上同樣做法（`Bitmap` 暫存 + `Canvas.drawBitmapMesh` 或逐像素）。參考光柵（Core）逐像素實作，作為金樣本。

### G-7 合成音

- **現值**：`C§9.2`：一個振盪器 + 一階低通；`noise` 是固定種子的 LFSR，每次一樣；`sfx.synth` 每秒 8 次；8 聲部。
- **新欄位（`Synth` 記錄，全部可省）**：

| 欄位 | 值域 | 預設 | 說明 |
| --- | --- | --- | --- |
| `filter` | `"low" \| "band" \| "high"` | `"low"` | 主層濾波器型別 |
| `q` | 0，或 0.5–12 | 0 | 0 = 舊的一階低通（逐樣本相同）；> 0 = 共振狀態變數濾波器（TPT SVF），截止／中心頻率 = `cutoff` |
| `noise` | 0–1 | 0 | 第二層：噪音層的音量 |
| `noiseBand` | `vec2(中心 100–12 000 Hz, q 0.5–12)` | `(3000, 1)` | 噪音層自己的帶通 |
| `noiseDecay` | 0.002–1 秒 | 0.05 | 噪音層的指數衰減時間常數（從起音開始，不跟主層 ADSR） |

- 每次呼叫的變化：**`sfx.synthSeed(patch, seed, {pitch, gain})`**（新的 `HOST` 函式，`host_abi::LATE`；`sfx.synth` 的簽名與元數凍結不動，等於 seed 0）。`seed` 是 0–15 的整數；LFSR 只有一個 65 535 步的週期，種子只是相位，所以取 16 個等距相位：`state_k = 0xACE1` 步進 `k × 4096` 次（`seed 0` = `0xACE1`；任兩者至少相距 4 095 步，有測試鎖住）；噪音層的 LFSR 從同一個起點再走 2 048 步。（取代原先的 `0xACE1 ^ (seed · 0x1F3D)`：有些種子彼此只差幾毫秒，也會溢位 u16。）只有噪音源（`wave = "noise"` 或 `noise > 0`）受種子影響，其他音色的種子在 `sfx` 字與快取鍵裡正規化成 0。快取鍵 `(fx_index, pitch, seed)`，每個音色最多 16 種變化，快取上限不變（≤ 2 MiB，淘汰最久未用）。
- 規範公式（決定性，`msun`）：SVF 用 Zavalishin TPT：`g = tan(π · fc / 48000)`、`k = 1 / q`、`a1 = 1 / (1 + g(g + k))`…（完整式寫進 `C§9.2`）；噪音層 = `LFSR2 · noise · exp(−t / noiseDecay)` 過自己的帶通 SVF，與主層相加後乘總 `gain`，再夾到 ±1。
- **速率**：`sfx.synth` 8 → 24 次／秒；同時發聲仍 8 聲部（`MPL_VM_MIXER_VOICES` 不變，ABI 不動），淘汰最早的。多指快捏時泡泡聲短（≤ 0.15 秒），24 次／秒的平均同時聲部約 3.6。
- **編碼**：
  - `fx_table` 新 tag `2` = `SynthPatch2`：`u8 wave, u8 filter, u8 pad = 0, f64[16]`（原 11 個 + `q, noise, noise_center, noise_q, noise_decay`；原文的 15 是筆誤）。只有用到新欄位的音色寫 tag 2；舊音色仍寫 tag 0，逐位元組相同。
  - `MPLStepOut.sfx[i]` kind 2：bits 16–19 = `seed`（舊宿主忽略高位，聽到 seed 0）。
- **記憶體**：0（快取上限不變）。**CPU**：SVF 每樣本約多 10 次乘加；一個 0.15 秒的音 7 200 樣本，背景佇列上 < 0.2 ms。
- **宿主**：快取鍵加 `seed`；新 FFI（舊函式與舊結構不動，對 tag 2 回 `MPL_VM_E_ARG`）：`MPLVmSynthPatch2`（起頭 `struct_size`）、`mpl_vm_fx_synth2`、`mpl_vm_synth_pcm2(patch2, semitone, seed, …)`、`mpl_fx_pcm2`，JNI `mplVmFxSynth2`／`mplVmSynthPcm2`；速率上限 24。`filter` 為 `band`／`high` 而 `q = 0` 是編譯期 `E-TYP-005`。

### G-8 連續觸感 `haptic.level`

- **現值**：`haptic.tap`（8 次／秒）、`haptic.pattern`（2 次／秒），沒有能即時調強度的連續觸感。
- **新指令**：`haptic.level(strength, {sharp: 0.5})`，`acts`，新的 `HOST` 函式（`host_abi::LATE`，fn_id 接在既有之後）。設定連續觸感的強度（0 = 停），量化到 1/15，`sharp` 量化到 1/3。
- **規則**：
  - 強度保持到下一次呼叫；**200 ms 沒有再呼叫就自動歸零**（程式忘了停也不會一直震）。按住泡泡時程式每格呼叫一次即可。
  - **實作（取代原先的「200 ms 歸零由 VM 判斷」）**：程式每格呼叫維持；VM 在最後一次呼叫後 `ceil(rate × 0.2)` 格送一個停止位元組（`0x40`）。強度非零期間 VM 每 `ceil(rate × 0.1)` 格重送一次；數值改變至多 8 次／秒（重送與停止不計，有自己的額度，不佔 `haptic.tap` 的 8 次／秒）。宿主的 200 ms 牆鐘 TTL 只是保險。
  - **舊宿主保護**：`MPLVmLimits` 追加尾欄位 `uint32_t features`（32 與 36 位元組兩種大小都收），bit 0 = `MPL_VM_FEATURE_HAPTIC_LEVEL`；沒設就永遠不送 bit 6 的位元組。（G-6 的透鏡之後用 bit 1。）
  - 每格只送最後一次的值。
  - 暫停、離開、低耗電、`device.reduceMotion`（降為 0）時立刻歸零；宿主另在別的 App 錄音或通話中、鍵盤按鍵震動關閉時歸零（觸覺調幅會被手機自己的麥克風聽到，是 `C§5.6` 的洩漏路徑）。`tap`／`pattern` 照常可疊在上面。
- **編碼**：`MPLStepOut.haptic[i]`：bit 7 = 0、**bit 6 = 1** 表示連續觸感，bits 0–3 強度（0–15）、bits 4–5 銳利度（0–3）。舊宿主不會收到這個位元組（見上面的 `features`）。
- **記憶體**：0。**CPU**：可忽略。
- **宿主**：iOS：`CHHapticAdvancedPatternPlayer` 播一個長的 continuous 事件，用 `sendParameters(.hapticIntensityControl / .hapticSharpnessControl)` 即時調；擴充套件裡 Core Haptics 是否可用仍是 M-05，不可用時以 `UIImpactFeedbackGenerator.impactOccurred(intensity:)` 每 33 ms 一下近似。Android：`Vibrator.hasAmplitudeControl()` 為真時用 `VibrationEffect.createWaveform` 的振幅序列，每 50 ms 依最新強度重發；否則量化成開／關。

### G-9 觸控：5 指、1 單位、壓力

- **現值**：`C§7.3`：4 指；座標量化 4 單位（`L§8.6` 第 4 條）；沒有壓力。
- **新值**：
  - **5 指**（編號 0–4）。手勢（`pinch`、`rotate`）仍看前兩根。
  - **座標量化到 1 單位**（`touch.pos`、事件的 `x, y`、`touch.delta`）。畫布模式沒有打字（`C§5.3`），程式也沒有數位輸出（`C§5.6`），4 單位的量化不保護任何打字資訊；泡泡只有約 12 單位寬，4 單位的格子讓命中與形變的位置明顯跳格。`L§8.6` 第 4 條改成「1 單位」。
  - **壓力**：`touch.force(id) -> num`（0–1，量化 1/16；沒有這根手指時 0）、`touch.hasForce : bool`（裝置真的回報壓力時為真）。沒有壓力感測的裝置：`hasForce == false`、按著時 `force == 1`。不以接觸半徑假冒壓力（`majorRadius` 在 iOS 上量化很粗，假冒會讓程式行為依機型而異）；程式可以用 `pad.held`／按住時間當替代。
- **ABI（向後相容）**：`MPLVmEnv` 末尾追加（`struct_size` 判斷）：`MPLVmTouchState touch4`、`double delta4[2]`、`uint8_t force_q[5]`、`uint8_t has_force`、`uint8_t tail_reserved[2]`。舊的 `struct_size` 視為 4 指、沒有壓力。`MPLVmTouchGestures` 本身不變（88 B）。路由器 `mpl_vm_router_*` 的手指上限 4→5，另加 `mpl_vm_router_force(router, id, force)`。
- **`MBC1`**：`touch.force`、`touch.hasForce` 是 `Touch` 能力的新 `HOST` 函式；照 `host_abi` 的排序規則，**新名字一律附加在該能力既有編號之後**（不重排），既有模組的 `fn_id` 不變。
- **記憶體**：0。**CPU**：0。
- **宿主**：iOS：`multipleTouchEnabled` 已開；第 5 指送進路由器；`traitCollection.forceTouchCapability == .available` 時送 `force / maximumPossibleForce`。Android：`MotionEvent.getPressure()` 只有在 `InputDevice` 的 `AXIS_PRESSURE` 範圍不是常數時才算 `hasForce`。

### G-10 固定步長子步

不做，理由在 G-1。

### G-11 選單的動態海報

- **現值**：`C§4.2` 第 2 點：選單不執行任何程式，只重播主 app 烘好的靜態海報清單。
- **新值（規範，追加到 `C§4.2` 第 2 點）**：海報可以是**動態海報**：主 app（或建置流程）在編譯時把喵罐跑幾秒、把畫面光柵成幀、編成**無損動態 WebP**；選單以 `motionBg` 的串流方式播放（`MDL1.md` §3.8：`IMAGE_DEF` kind 1，**常駐最多 2 個解碼幀**）。選單仍然**不建立 VM**、不執行程式。
- **烘焙（規範）**：
  1. `on start`，跑 `cart.poster` 格（同靜態海報）。
  2. 再跑 `cart.posterLoop` 秒（新 `cart` 鍵，0–6 秒，預設 0 = 只有靜態海報），輸入是 `C§8.5` 的合成輸入循環（tick 10 按下、20 放開、40–60 拖曳…，每 90 格重複），每 `rate / 15` 格取一幀（15 fps）。
  3. 每幀用 Core 的參考光柵畫成 RGBA（長邊 ≤ 480 = `STREAM_IMAGE_MAX_SIDE`，畫布 320×160 → 480×240，1.5×）。
  4. 每幀過文字閘門（`E-SAF-003`，含 `GLYPH_RUN`）與 QR 閘門（`E-SAF-004`）；閃爍上限本來就在 VM 的限制器裡，烘出來的畫面就是使用者會看到的畫面。
  5. 編碼：WebP 擴充格式（`VP8X` + `ANIM` + 每幀 `ANMF`），每幀是無損 `VP8L`，只包含和前一幀不同的最小矩形（`ANMF` 偏移須為偶數，向外對齊），處置方式「不處置」、混合「不混合」；迴圈無限。逐位元組決定性（同一份原始碼、同一個 kit 得到同一串位元組）。
  6. 上限：≤ 90 幀、≤ 2 MiB；超過就降到靜態海報並在 Studio 提示，不是錯誤。
- **誰烘**：隨 app 附帶的作品在 **Core 建置時**烘好，放進 `Resources/`，有測試鎖住「重烘等於已提交的位元組」；使用者匯入的喵罐由主 app 在匯入時烘（選單縮圖用使用者的 kit 與外觀再烘一次，`C§11`）。
- **減少動態效果**：選單只顯示靜態海報（第一幀之前的那張靜態清單），不解碼動態海報。
- **記憶體（選單）**：每個在動的格 2 × 480×240×4 = 0.9 MiB；**同時最多 2 格在動**（使用者目前看到的、置中的兩格），其他格顯示靜態海報清單。選單 ≤ 1.8 MiB，離開選單即釋放。
- **CPU（選單）**：系統解碼器每幀解一張 480×240 無損 WebP，15 fps。
- **Core**：`kdl::poster::bake_motion`（新）、`cart.posterLoop` 鍵、WebP 動畫封裝（用工作區已鎖版本的 `image-webp` 做單幀 `VP8L`，`ANIM/ANMF` 封裝自己寫）、FFI `mpl_poster_motion`、建置工具與鎖位元組的測試。
- **宿主**：選單的海報格接受動態海報：iOS `CGImageSourceCreateWithData` + 逐幀 `CGImageSourceCreateImageAtIndex`（`kCGImageSourceShouldCache: false`）；Android `ImageDecoder.decodeDrawable` → `AnimatedImageDrawable`（同 `CustomSkinLoader`）。可見度管理：不在畫面上就停並釋放。

### 規格修訂：不再導去 App

作品只放在鍵盤。以下引用改掉「導去 App 播放」的部分；主 app 播放器作為 Studio 預覽與修復迴圈仍然存在，但**不列隨 app 附帶的作品**。

| 位置 | 原文要點 | 改成 |
| --- | --- | --- |
| `C§16.2`（約 1042 行） | 記憶體不足時「請在 app 內播放」並提供主 app 播放器入口 | 只在選單上顯示中性提示「目前記憶體不足，稍後再試」，沒有按鈕、沒有連結，不提 App |
| `HOSTS.md` §7（約 974 行） | 「這個喵罐可以在喵撲 app 裡玩」 | 同上的中性提示 |
| `C§2.1` 主 app 播放器那段 | 「也是 B、C 任何一步被退回時的去處」 | 刪去這半句；主 app 播放器是 Studio 的預覽與修復迴圈，只列使用者匯入的喵罐 |
| `C§2.5` 步驟 C 被退回 | 匯入畫面寫「這個喵罐可以在喵撲 app 裡玩」 | 匯入畫面只寫中性的「目前只能在 Studio 預覽」，不出現「玩」 |
| `C§12.2`、`C§13.1`、`L§17.3`、`HOSTS.md` 的頻率列 | 「主 app 播放器可 60」 | G-1：擴充套件照宣告值，最高 60 |

## 4. 編碼變更總表

| 格式 | 變更 | 既有位元組 |
| --- | --- | --- |
| `MDL1` | 版本 4 加 `0x5F LENS`（只在畫布 VM 清單）；`GLYPH_RUN`、`PIXEL_BITS` 開放給 VM 發出 | 不用新指令的清單版本與位元組不變；`keyboard.theme` 不受影響 |
| `MBC1` 檔頭 | 無 | — |
| `MBC1` 上限 | 檔案 48→64 KiB | — |
| `MBC1` `DRAW` | 新 op：`GLYPH_RUN 45`（`glyphRow`）、`PIXEL_BITS 46`（由 `zjCat`／`zjStamp` 展開，compiler 發的是虛擬子指令，VM 展開）、`LENS 5F` | 舊模組不含 |
| `MBC1` `HOST` | `Touch`：`touch.force`、`touch.hasForce` 附加在後；`Haptic`：`haptic.level` 附加在後；`Device`：`zj.*` 跟外觀的色票附加在後 | 既有 `fn_id` 不變 |
| `ext_table` sprite | 第 4 位元組 `pad` → `flags`；`flags & 1` 寬調色盤 | `flags = 0` 逐位元組相同 |
| `ext_table` fx | 新 tag 2 `SynthPatch2` | 舊音色仍 tag 0 |
| `MPLStepOut` | `sfx` kind 2 的 bits 16–19 = seed；`haptic` bit 6 = 連續觸感 | 舊值不變 |
| `MPLVmEnv` | 末尾追加第 5 指與壓力（`struct_size` 判斷） | 舊大小照收 |
| `MPLVmCart` | `reserved` → `mdl_max` | 0 = 舊行為 |
| `cart` | 新鍵 `posterLoop` | 省略 = 0 |

## 5. 交接清單（Core 以外，Core 不做）

**iOS（`Meowpuut-iOS`，鍵盤擴充套件與主 app）**

1. G-0：畫布點陣圖用裝置像素（≤ 3×；iPad 寬 ≤ 2 048），兩張緩衝離開即釋放。
2. G-1：拿掉 60→30 夾限；`view` 降頻依負載（p95 > 70% 格長降為隔格，< 50% 持續 2 秒恢復）；低耗電 15 Hz。
3. G-2：`keys` 版面的字形類裁切加入 `GLYPH_RUN`、`PIXEL_BITS`；畫布載入像素圖集（字景圖集已釋放時）。
4. G-3：sprite 緩衝 4 096 B、紋理最大 32×32。
5. G-6：`MDL1` 重播器支援版本 4 的 `LENS`（建議連同 `BLUR_GROUP` 一起，用同一套目的地拷貝）；`MPLVmCart.mdl_max = 4`；`MPL_VM_E_UNSUPPORTED` 的選單呈現（中性提示）。
6. G-7：合成音快取鍵加 `seed`；呼叫新的 `mpl_vm_synth_pcm` 參數；`sfx.synth` 速率 24／秒。
7. G-8：`haptic` bit 6 → Core Haptics 連續播放器（或 `UIImpactFeedbackGenerator` 近似），200 ms 續命規則。
8. G-9：第 5 指、`force` 送進路由器；`MPLVmEnv` 新尾段。
9. G-11：選單海報格播放動態海報（`CGImageSource` 逐幀、常駐 ≤ 2 幀、同時 ≤ 2 格、Reduce Motion 用靜態）。
10. 文案：記憶體不足提示改中性、不導去 App；App 的畫布播放器不列隨附作品。
11. 量測：60 Hz 下兩件作品的 VM 與重播 p95、進出 20 次的常駐記憶體、峰值（記入 `C§18.4`）。

**Android（`Meowpuut-Android`，IME 與主 app）**

1–11 同上，平台對應：`Choreographer`、`Bitmap` 工作執行緒重播、`Canvas.drawBitmapMesh`／逐像素透鏡、`Vibrator` 振幅控制、`MotionEvent.getPressure()`（`AXIS_PRESSURE` 判斷）、`ImageDecoder`/`AnimatedImageDrawable`。

## 6. 測試計畫（Core）

| 項目 | 測試 |
| --- | --- |
| 內建主題位元組不變 | 既有的 `thm_builtin`、`MDL1` 金樣本、`SNAP` 測試全過，不更新任何金樣本 |
| 舊模組位元組不變 | 既有 `mbc_compile`、`cap_g16_synth`、`flappy_cat_*` 的位元組斷言不更新 |
| G-2 | `keyboard.canvas` 預算數字；`glyphRow` 的字元選擇公式、字格上限、文字池被拒（`E-CAP-003`）、字池與 `meowpuut_glyph` 相同 |
| G-3 | 32×32、32 個、15 色、固定色的編解碼往返；`flags = 0` 位元組不變；超限被拒；`keyboard.theme` 仍 16×16 |
| G-4／G-5 | `zjCat` 展開的 `PIXEL_BITS` 與 `CatSpriteBuf::build` 逐格相同；`zj.*` 值與字景調色盤相同 |
| G-6 | `LENS` 編解碼、驗證值域、版本 4 協商（`mdl_max < 4` 拒絕建立）、參考光柵的映射（`edge = 1` 圓周連續） |
| G-7 | `q = 0` 與舊合成逐樣本相同；SVF 的頻率響應（中心頻率增益）；同 seed 相同、不同 seed 不同；tag 2 往返 |
| G-8 | `haptic.level` 編碼、200 ms 歸零、每格只送最後一筆 |
| G-9 | 1 單位量化、第 5 指、`force` 量化、舊 `struct_size` 相容 |
| G-11 | 動態海報決定性（兩次烘焙位元組相同）、`image-webp` 解碼回來的幀與光柵相同（無損）、幀數與大小上限、閘門 |

## 7. 未決

- U-1：60 Hz 與裝置像素點陣圖在最舊支援機型上的實測（宿主交接 11）。若超出預算，處理方式是**最佳化重播**，不是降回 30 或降解析度（原則 1）。
- U-2：完整字景 `draw.field` 進畫布（場景引擎與圖集常駐約數 MiB）。
- U-3：起跳、受驚、探頭、伸爪是否成為第一方字景姿勢（G-4）。
- U-4：iOS 鍵盤擴充套件裡 Core Haptics 的可用性（M-05，G-8 的降級路徑已定）。

## 8. 設計複查後的修訂（2026-12-06）

四個角度（程式碼準確度、安全與隱私、可行性與成本、決定性與規格）各一位複查者，再各由一位反方驗證；下表是驗證後成立的發現與處理。本文前面各節若與本表衝突，以本表為準。

| 項目 | 發現 | 處理 |
| --- | --- | --- |
| G-7／G-8／G-9 的 `HOST` 編號 | `host_abi` 的 `fn_id` 是同一能力內按名稱排序，不是追加；新增 `haptic.level`、`touch.force` 會讓已出貨模組的呼叫換號 | 已修：8.0 的表凍結（`tests/host_abi_frozen.rs` + `golden/host_abi_8_0.txt`），之後的名稱寫進 `host_abi::LATE`，編號接在 8.0 表之後 |
| G-7 `seed` | `sfx.synth` 加選項會改變它的參數格數，舊模組載入失敗 | 不改 `sfx.synth`；種子走新函式（列在 `LATE`） |
| G-7 種子公式 | `0xACE1 ^ seed·0x1F3D` 有幾個種子只差幾毫秒的相位；溢位未定義；兩個 LFSR 同序列 | 改成 16 個起始狀態的常數表（相位間距 4096 步），雜訊層 LFSR 錯開 2048 步；沒有雜訊源的音色種子正規化成 0 |
| G-7 FFI | `MPLVmSynthPatch` 沒有 `struct_size`，裝不下新欄位；改既有函式簽名不相容 | 新增 `MPLVmSynthPatch2`、`mpl_vm_fx_synth2`、`mpl_vm_synth_pcm2`、`mpl_fx_pcm2`；舊函式對 tag 0 逐位元組不變 |
| G-8 | 毫秒的自動歸零與 tick 不對齊；和 `haptic.tap` 共用 8 次／秒；舊宿主會把位準位元組當成輕觸；通話中可成為音訊通道 | 獨立的速率桶（≤ 8 次變化／秒）；非零時每 `ceil(rate·0.1)` 格重送；宿主 200 ms 只當安全網；建立時以 `MPLVmLimits.features` 位元 0 告知宿主會播，舊宿主收不到；別的 app 錄音或通話中、按鍵震動關閉、減少動態效果時宿主歸零 |
| G-9 | 舊 `struct_size` 不會被接受；隱私條文還有多處寫 4 單位、無壓力；1 單位的理由只適用 `keyboard.canvas` | `set_env` 收新舊兩種大小；1 單位只給 `keyboard.canvas`，其他宿主仍 4 單位；壓力只在 canvas；Android 的 `hasForce` 預設 false，只在觸控筆或驗證過的硬體才開；`C§5.4`、`C§7.3`、`C§7.4`、T-05 一併改 |
| G-6 協商 | `MPLVmCart.reserved` 不存在且是輸出結構；`MPL_VM_E_UNSUPPORTED` 不存在 | 宿主能力改成建立時的輸入：`MPLVmLimits.features` 位元 1 = 會播 `LENS`；新增 `MPL_VM_E_UNSUPPORTED = -15` |
| G-6 版本 | 放進 `MDL1` v4 等於要求宿主先做完 `BLUR_GROUP` 等 P2 | `LENS` 不綁 v4：由 `features` 位元 1 另行允許，`MDL1.md` §3.5 規則 3 註明畫布清單的例外 |
| G-6 安全 | 透鏡會把 pad 外的字形放大進 pad 內；限制器看不到透鏡 | `keys` 版面把 `LENS` 也算字形類裁掉；`LENS` 以取樣區平均色進限制器，必要時改寫成同大小的填色 |
| 閃爍（橫跨 G-2～G-6） | `SPRITE`、`CAT` 從來不進限制器；新的 `PIXEL_BITS`、`GLYPH_RUN` 也沒列 | 已修：見 G-3「安全（閃爍）」；`zjCat`／`zjStamp` 的每層與 `glyphRow` 的兩色都進限制器，覆蓋率按實際格數 |
| G-1 × 限制器 | 只比較相鄰兩格，60 Hz 下 ≤ 0.86 的慢速明暗變化永遠不算；30 Hz 也漏 ≤ 0.43（8.0 就有） | 已修：每格與全畫面各記「上一個極值」，離它 ≥ 0.1 才算一次轉換，同方向繼續走時錨點跟著走 |
| G-1 × 時窗 | 限制器每次 `view` 推進一格 `dt`，宿主少取 `view` 時 1 秒時窗被拉長，正常動畫被過度壓色 | 已修：用兩次 `view` 之間的 tick 數 × `dt`（邏輯時間） |
| G-1 決定性 | `set_env` 仍接受任何頻率 | 不在 Core 強制（現行宿主會把 60 夾到 30，強制會讓它們失敗）；交接：G-1 宿主傳宣告值，`L§15` 註明舊宿主的例外 |
| G-2 公式 | `hash32` 不存在；字池隨字型與決定 11 變動 | 已修：見 G-2（`mix32`、凍結字池） |
| G-2 安全 | 種子能選字，可拼注音詞；文字閘門沒讀 `GLYPH_RUN`；暫存器可帶文字池號 | 已修：字形由宿主種子導出的 `key` 決定；`text_gate` 讀 `GLYPH_RUN`；池號夾進裝飾池 |
| G-3 | `SPRITE` 寫死 16 像素；`zj.*` 跟外觀走的色放不進調色盤；QR 閘門可被同側雙色、分拆、kit 色、`web.playground` 繞過；粒子 16–31 號 | 已修：見 G-3；`zj.*` 全為常數；粒子的 sprite 編號上限 32 |
| G-5 | 印章不是單色 | 已修：每色一個 `PIXEL_BITS` |
| G-11 | 裝置上不能用參考光柵（`L§7` 第 13 步；沒有字型與貓圖）；`rate/15` 不是整數；輸入迴圈未定義；循環接縫與兩格同播的閃爍；Android API 26–27 解不了動態 WebP | 改成兩段：Core 產每幀 `MDL1` 清單（每格都跑 `view`、按整數格取樣、文字閘門），宿主用自己的重播器畫，再交回 Core 跑 QR 閘門、含接縫的閃爍檢查並封裝 WebP；位元組鎖只鎖清單；API < 28 顯示靜態海報 |
| 記憶體帳 | VM 256 KiB 的帳、清單緩衝、iPad 的點陣圖 | `L§17.2` 改為 204 KiB（位元組碼 64 KiB）；其他列入 §5 交接的進入前餘裕計算 |
