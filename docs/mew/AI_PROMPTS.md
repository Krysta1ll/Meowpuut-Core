# 喵嗚（Mew）外部 AI 提示模板 · `@meow 8.0`

狀態：規範，`@meow 8.0`（喵嗚 Mew 8.0）。模板裡內嵌的 Mew 範例都收在語料庫 `crates/meowpuut-script/tests/corpus/` 裡，由 `cargo test -p meowpuut-script --test corpus` 檢查。模板還沒有在 §11 的評測裡實際貼給外部模型跑過；文中的預算數字抄自 `LANGUAGE.md` §17，同樣是「未驗證」。

> 語言名稱：喵嗚／Mew。檔頭是 `@meow`、副檔名是 `.meow`、圍欄標籤是 ```meow。可分享單位暫稱「喵罐（cart）」。
>
> 模板裡出現語言名的地方一律用插槽 `{{LANG_NAME}}`，定名後只改一處。

本文是 `LANGUAGE.md` 的姊妹文件，受它約束。兩者不一致時以 `LANGUAGE.md` 為準。宿主的 API 表（繪圖簽名、姿勢、圖示、片語、資料欄位）抄自 `HOSTS.md` §3，畫布的 pad、輸入與聲音抄自 `CANVAS.md` §6、§7、§9；模板裡的表必須和那兩處一致，出貨時由 `mpl_prompt` 從同一張 `HostProfile` 表產生。第 1 版撰寫時那兩份文件還不存在，所以模板裡的繪圖表只有六個動詞、Nyadeco（喵扮）只有小工具一個宿主；第 2 版已經補齊。

路徑縮寫：`L§n` = `LANGUAGE.md` 第 n 節；`H§n` = `HOSTS.md`；`C§n` = `CANVAS.md`（都在 `docs/mew/`）。

---

## 0. 一頁摘要

- 使用者的流程不變：在 Studio 複製提示詞 → 貼給任何外部 AI → 把回覆整段貼回來。App 不內嵌也不代理任何 AI 服務。
- 一份提示詞 = **固定前言 + 語法卡 + 宿主規則 + 紅線 + 一個旗艦範例 + 「【我的需求】：」**。語法卡只有一份，四種用途共用。
- 四種用途：鍵盤主題（T-THEME）、反應式主題（T-REACT）、畫布程式（T-CANVAS）、通用 Nyadeco（喵扮）元件（T-DECO，帶 kit 插槽；七個 `deco.*` 宿主各有一段宿主規則，§7.2）。
- 失敗時，Studio 把診斷包成**修復提示**讓使用者貼回同一個 AI。設計目標是兩輪內修好（L§12.2；依據薄，未驗證）。
- 模板文字最終由 Rust 的 `mpl_prompt(host, kit_json)` 從表格產生（L§16.5、L§16.6）。本文的全文是 v0 參考稿，也是那個產生器的黃金輸出。
- **在實機量測修訂 L§17 之前，任何含預算數字的模板都不得出貨**（L§17 開頭的規定）。

---

## 1. 設計原則

| # | 原則 | 依據 |
| --- | --- | --- |
| 1 | 範例比文法重要。提示裡不放 EBNF，只放語法卡和一個完整、可執行的範例。 | 「把完整文法放在示範前面沒有帶來改善」（Grammar Prompting，未驗證：只看到摘要） |
| 2 | 語法卡約 100 行。 | Anka 用約 100 行的語法指南零樣本達到 99.9% 解析成功（兩個模型、一個領域） |
| 3 | 每件事只教一種寫法。正規化器會原諒的拼法（`const`、`function`、`===`、`i++`、`Math.sin`，L§13）**不寫進提示**，只列在「不要這樣寫」。 | 同上 |
| 4 | 允許模型先用兩三句話說明構想，但腳本只能出現在**最後一個** ` ```meow ` 區塊。 | 格式限制越嚴，推理類任務表現越差（未驗證）；既有擷取器本來就容忍前後的聊天文字 |
| 5 | 提示用繁體中文，程式碼與識別字用 ASCII，診斷用英文原文。 | 既有模板是中文（`crates/meowpuut-skin/src/ugc_safety.rs:200`）；診斷是英文（L§12.1） |
| 6 | 紅線放在範例**之前**，並且每條都寫出「改成什麼」。 | 只說「不可以」的規則，模型修不回來 |
| 7 | 範例一律原創。不出現任何商業遊戲、品牌、角色的名字，識別字也不行。 | L§2.4；安全閘門 `E-SAF-001`／`E-SAF-002` |
| 8 | 文案不說「app」「應用程式」「商店」。產物叫主題、元件、畫布程式、小遊戲。 | L§8.6 第 10 點 |
| 9 | 模板不是手抄的。語法卡、宿主規則、列舉表都從 `HostProfile` 與檢查器共用的表格產生，CI 用真正的檢查器跑模板裡的範例。 | 現行 6.0 模板是手抄的，會和驗證器漂移；L§18 測試 14 |

---

## 2. 模板的組成

### 2.1 組裝

```
PROMPT = PREAMBLE(用途) + TASK(用途) + CARD + HOST_RULES(宿主) + REDLINES(用途)
       + EXAMPLE(用途) + TAIL
```

| 片段 | 來源 | 會隨什麼改變 |
| --- | --- | --- |
| `PREAMBLE` | 固定文字，每種用途一段 | 產品文案 |
| `TASK` | 固定文字 | — |
| `CARD` | §3，四種用途完全相同 | 語言版本 |
| `HOST_RULES` | 由 `HostProfile` 產生：能力、事件、view 名、`cart` 鍵、座標空間、預算 | 宿主 |
| `REDLINES` | 固定文字 + 宿主的禁項 | 用途 |
| `EXAMPLE` | 黃金範例檔，CI 檢查 | 用途 |
| `TAIL` | 一句邀請 + `【我的需求】：` | — |

Studio 複製到剪貼簿的是 `PROMPT + 使用者的心願`，和今天 `store.aiPromptTemplate() + wish` 的做法相同。

### 2.2 插槽

模板裡用 `{{NAME}}` 表示產生時才填的值。它和語言的 `${…}` 插槽無關。

| 插槽 | 填什麼 | v0 的值 |
| --- | --- | --- |
| `{{LANG_NAME}}` | 語言名 | `喵嗚` |
| `{{HOST}}` | 宿主 id | 例：`deco.widget` |
| `{{HOST_RULES}}` | §7.2 的宿主規則段 | 七個 `deco.*` 宿主各一段 |
| `{{KIT_BLOCK}}` | 使用者目前 kit 的 `kit { }` 區塊（Nyadeco 是 `kit.meow` 的內容；沒有 kit 時是內建預設） | 見 §7.1 |
| `{{DRAW_TABLE}}` | 繪圖動詞與簽名（`H§3.1`） | 見 §6.2 |
| `{{CAT_TABLE}}` | `draw.cat` 的角色與姿勢（`H§3.3`） | `"mimimo"`、`"momo"`；姿勢 `sit walk run sleep loaf stretch blink puff glide tumble cheer sad peek` |
| `{{ICON_TABLE}}` | `draw.icon` 的圖示名（`H§3.3`） | 31 個，見 §6.2 |
| `{{SFX_TABLE}}` | `sfx.play` 的音色（`C§9.2`） | `"pop"`、`"chime"`、`"thud"`、`"drip"`、`"tock"` |
| `{{PHRASES}}` | 片語表 `L.*`（`H§3.4`） | 20 個，見 §6.2 |
| `{{SOURCE}}`、`{{DIAGNOSTICS}}`、`{{RUNTIME_NOTES}}`、`{{CARD_SLICES}}` | 修復提示用，見 §8 | — |

### 2.3 長度

| 項目 | 目標 | 理由 |
| --- | --- | --- |
| 整份提示（不含心願） | ≤ 14 000 個 Unicode 字元（第 1 版是 12 000；補齊繪圖表與片語表之後 T-CANVAS 約 12 500，未實際計數） | 現行 6.0 模板約 9 000 字元（`crates/meowpuut-skin/src/ugc_safety.rs:200-309`），使用者已經習慣貼這個長度。各家聊天介面的輸入上限：未驗證 |
| 語法卡 | ≤ 120 行 | 原則 2 |
| 範例 | ≤ 100 行 | 範例越長，模型越容易照抄它的結構；token 上限是 6000（L§3.4） |
| 修復提示 | ≤ 原腳本 + 3 000 字元 | 腳本最大 32 KiB |

---

## 3. 語法卡（`CARD`）

四份模板都原樣包含這一段。以下圍欄內就是模板文字。

````text
【{{LANG_NAME}} `@meow 8.0` 語法卡】

A. 檔案形狀
- 第一行固定是 `@meow 8.0 for <宿主>`，後面是一個個「項目」。
- 項目順序：cart → kit → params → struct → let → sprite → 宣告區塊 → save → state → fn → 著色器區塊（deckShader / capShader）→ on → view。
- 區塊一律用 { }。縮排沒有意義。一行一個敘述，不需要分號。
- 在 params / struct / let / state / save / fn / on / view 裡：註解只能用 //，`#` 永遠是顏色。
- 這個語言「沒有」：loop、match、遞迴、閉包、把函式當值、import、null、字串串接、
  會長大的陣列、map、class、try。不要寫它們。`while` 可以用（只在 `on` 與純函式裡，每次回邊都扣燃料），迴圈能用 `for` 就用 `for`。

B. 型別
  num                唯一的數字型別
  bool               if 的條件必須是 bool，不能直接放數字
  color              #RGB #RRGGBB #RRGGBBAA；亮／暗成對寫 scheme(#亮, #暗)
  vec2 vec3 vec4     vec2(x, y)、vec3(1.0)、v.x、v.xy、v.rgb；向量可以直接乘除一個數字：uv * 2.0
  "a" | "b"          列舉，就是一組固定的字串；宿主的姿勢、圖示、音色也是列舉，只能寫表上有的字
  [num; 8]           定長陣列
  list<T, N>         定容清單，只能放在 state，N 最大 256
  struct             struct Gate { x: num, open: bool }
  text               畫得出來的文字：fmt("{}", n) 的結果，或片語 L.score 這類名字；只能交給 draw.text / a11y
- 數字不會自動變成 bool 或字串。同一個名字不能宣告兩次（不能遮蔽外層的名字）。
- 單位後綴只有 deg ms s min pt，緊貼數字：90deg、250ms。沒有百分比，寫 0.4。% 是取餘數。

C. 宣告
  params { hue: num = 0.5 in 0..1    n: num = 4 in 2..6 step 1 }   // 使用者的滑桿，最多 12 個，直接用名字讀
  let W = 320                                                      // 頂層常數：可以用 params 和其他常數算，不能用 kit.* / time / rand
  struct Gate { x: num, gapY: num, passed: bool }
  state { phase: "ready" | "play" = "ready"   y: num = 80   gates: list<Gate, 4> }
  save { best: num = 0 }                                           // 只能 num / bool，最多 16 個
  fn area(w: num, h: num) -> num { return w * h }                  // 參數傳值；省略型別就是 num
- state 和 save 的欄位，讀寫都必須帶前綴：state.y、save.best。

D. 敘述
  let a = 1          // 不可變
  var b = 2          // 可變
  b += 1             // 只有 = += -= *= /=，沒有 ++
  if c { … } else if d { … } else { … }
  let m = c ? 1 : 2
  for i in 0..n { … }             // 0 到 n-1。上界必須是常數、有範圍的 param、len(xs)、min(e, 常數)，或宿主給的常數（pad.count）
  for g in state.gates { g.x -= 1 }   // g 是元素本身，可以直接改
  break   continue   return
- `let g = state.gates[0]` 得到的是複本，不能改它。要改就寫 state.gates[0].x = …，或用上面的 for。
- 單一迴圈最多 4096 次。除以 0 得 0，陣列越界讀到 0，不會當掉。

E. 清單（只在 on 裡修改）
  len(xs)   xs.push(v)   xs.remove(g)   xs.removeAt(i)   xs.clear()   xs[i]
- push 滿了回傳 false。remove(g) 只能寫在 `for g in xs` 裡面。
- 正在 for 同一個清單時，不能 push / removeAt / clear；把它們移到迴圈後面。

F. 進入點
  on start { … }      載入時一次
  on tick { … }       固定頻率
  on pause { … }  on resume { … }
  view { … }          畫一格
- on 裡：可以寫 state / save，可以用 rand.*、sfx.*、haptic.*（宿主有給的話）。不能呼叫 draw.*。
- view 裡：只能讀（state、save、time.t 都可以讀）、只能呼叫 draw.* 和 a11y。不能寫 state，不能用 rand（要「看起來隨機」用 hash(i)）。
- 一個函式不能同時畫圖又改狀態。函式之間不能互相遞迴呼叫。
- 運動只有一種寫法：每秒的速度乘 time.dt。例：state.y += state.vy * time.dt

G. 內建函式（直接寫名字，不要加 Math.）
  數學  sin cos tan asin acos atan atan2(y, x) exp log pow sqrt abs sign floor ceil round fract
        mod(a, b) min max clamp(x, lo, hi) mix(a, b, t) step smoothstep(e0, e1, x)
        length distance dot normalize cross
  輔助  remap(x, a0, a1, b0, b1)  wrap(x, lo, hi)  lerpAngle(a, b, t)
        ease("in" | "out" | "inOut" | "spring" | "bounce", t)  hash(n)  noise(x)  noise2(p)  len(xs)
  顏色  rgb(r, g, b)  rgba(r, g, b, a)  hsl(h, s, l)  alpha(c, a)  shade(c, amount)  scheme(亮, 暗)  mix(c1, c2, t)
  其他  contrast(a, b)  ensureContrast(fg, bg, ratio)
        hitBox(ax, ay, aw, ah, bx, by, bw, bh)  hitCircle(ax, ay, ar, bx, by, br)
        fmt("{}", a)  fmt("{:02}", a)  fmt("{:.1}", a)        // 最多 4 個數字
  （「其他」這一列不能用在著色器函式裡。）

H. 永遠可用的名字
  kit.deck kit.deck2 kit.bar kit.ink kit.inkSoft kit.pill kit.pill2 kit.pillText
  kit.accent kit.accent2 kit.key kit.keyUtil kit.keyText kit.border      顏色，會自動跟亮／暗
  kit.radius kit.stroke（數字）  kit.dark（bool）  kit.font（"system" | "rounded" | "serif" | "mono" | "pixel"）
  （kit.material、kit.motif 也存在，但繪圖用不到它們）
  device.scheme（"light" | "dark"）  device.reduceMotion  device.lowPower  device.locale（"zh" | "en" | "ja"）
- 其他名字（time、rand、draw、clock…）要看下面「這個宿主給你的東西」。沒列出的就是沒有。

I. 不要這樣寫 → 改成
  score += 1                       → state.score += 1
  loop { … }                       → for i in 0..N { … break … }（`loop` 保留不可用；`while cond { … }` 可用）
  let g = state.xs[i]; g.x = 1     → state.xs[i].x = 1
  "得分 " + n                      → fmt("{}", n)
  if n { … }                       → if n > 0 { … }
  0 < x < 10                       → 0 < x && x < 10
  40%                              → 0.4
  #111 / #EEE                      → scheme(#111, #EEE)
  draw.setColor(c); draw.rect(…)   → 顏色直接當參數傳進去
  draw.rotate(a) 單獨一行          → 包在 draw.push() … draw.pop() 之間
  needs: haptics                   → haptic
  在 on 裡畫圖、在 view 裡改 state  → 邏輯放 on，畫圖放 view
````

語法卡刻意沒寫的東西：

| 沒寫 | 為什麼 |
| --- | --- |
| EBNF | 原則 1 |
| 正規化器會修的拼法（L§13） | 原則 3。寫進去等於教第二種寫法 |
| 層級 T0–T3 | 層級是推斷的（L§7），模型不需要知道這個詞 |
| `sprite` | 放在需要它的宿主規則裡（§6.2），主題模板用不到 |
| `scheme` 的細節 | 語法卡只寫一句；它在運算式裡等於「深色時取第二個」（L§5） |
| 向量與純量的混合多載表（L§11.1） | 語法卡寫一句「向量可以直接乘除數字」；`mix(vec3, vec3, 數字)` 這類寫法模型本來就會 |
| 位元組碼、繪圖清單、燃料成本表 | 模型不需要 |
| `str` 型別的細節 | 只當列舉符號用，語法卡用 `"a" \| "b"` 帶過 |

---

## 4. 模板 T-THEME：鍵盤主題

宿主 `keyboard.theme`，最高 T1。整份腳本在主 app 裡烘成今天的 `theme.json`（L§8.4 a），鍵盤擴充套件看到的和今天完全一樣。

這份模板取代 `AI_THEME_PROMPT_TEMPLATE`（`crates/meowpuut-skin/src/ugc_safety.rs:200-309`）。宣告區塊的語法段落**直接沿用**現行模板的第 215–231 行（空間漸層、圖騰、物理、聲學、表面、鍵帽、機關、版面），只改兩處：第 1 點的著色器簽名換成 `use` 寫法（下方【著色器】段），以及所有「`@meow 6.0`」字樣換成「`@meow 8.0`」。

````text
【關於喵撲輸入法（Meowpuut）】
喵撲輸入法是一款跨平台的離線中英日輸入法，候選列上住著兩隻小貓（米米莫與 Momo），打字內容全程不離開裝置。
它的「主題工坊」用一種叫 {{LANG_NAME}} 的小語言描述主題：寫好的腳本貼進去，就會變成一套鍵盤外觀。

【你的任務】
請擔任喵撲的材質與互動設計師，依照最下面的風格需求，寫出「一份」合法的 `@meow 8.0` 鍵盤主題腳本。
你可以先用兩三句話說明構想；腳本必須完整放在最後一個 ```meow 區塊裡，區塊後面不要再寫東西。

{{CARD}}

【這個宿主給你的東西：keyboard.theme】
- 第一行寫：`@meow 8.0 for keyboard.theme`
- 這是「烘一次」的主題：你的 params / let / 插槽只在使用者安裝或拉滑桿時算一次。
  所以這裡沒有 state、save、on、view，也沒有 time、rand、draw。會動的東西只能寫在著色器函式裡。
- 插槽：宣告區塊裡任何一個數字或顏色都可以換成 `${運算式}`，單位寫在大括號外面：
    deck: ${paper} -> ${shade(paper, -0.06)} @ 180deg
    scale ${0.9 + 0.2 * i}x        at ${(i + 0.5) / n * 100}% 82%
  位置、比例這類數字的插槽後面一定要寫單位（% 或 x）；不寫單位會被擋下來。
  插槽裡只能用 params、頂層 let、字面量、迴圈變數和內建函式。
  調色盤是亮、暗各一塊，每格只收「一個」顏色；`scheme(...)` 只能填進本來就寫 `#亮 / #暗` 的位置。
- 產生器：只有在 layers、motifs、rigs 三種區塊裡，可以寫
    for i in 0..n { 一行宣告 }      if 條件 { 一行宣告 }
  展開後不能超過上限：motifs 8、layers 16、rigs 12。
- 一定要有的區塊：至少一個 palette（建議 palette light 和 palette dark 都寫）。
  建議也寫：surface、keycap、effects、layout、type；省略的區塊會用預設值。

【宣告區塊語法】
- 對比度紅線（亮、暗兩套都要過）：ink/barBg、keyText/keyChar、keyText/keyUtility、pillText/pill[0] ≥ 4.5:1。
  用 params 產生顏色時，請用 ensureContrast(fg, bg, 4.5) 保住文字色。
- 零字零圖：不含名稱、作者、圖片或單鍵文字；`marks` 只能是 0~6 個純標點。
  - `keycap` 內可以寫 `spatial:`（C7b）：`spatial: gradient <horizontal|vertical|radial|diagonal> [#A, #B, …] [/ [#暗A, #暗B, …]] [強度%] zone <checkerboard|vowels|splitHands> #填色 [/ #暗填色] jitter <度>deg r <pt>pt hand <pencilDouble|inkBleed|stitchStamp>`。各段都可省略、順序不拘；漸層色標至少兩個。`keycap` 的 `spatial:` 是逐鍵的質感，不是全鍵盤背景；全鍵盤漸層請用調色盤的 `deck: #A -> #B @ 角度deg`，或寫 `deckShader`。
  1. 參數化圖騰（`motifs` 最多 8 個）與個性樹脂鍵帽（`keycap` 內 `artisan`）
     - 圖騰種類：`mountainRange|moonPhase|waveCrest|sunburst|compassRose|archway|honeycomb|circuitTrace|pawSeal|toriiGate|enamelCrest|lotusPetal|constellationMap|musicStaff|waxSeal|bambooLeaf`
     - `motifs { <kind> at <X%> <Y%> scale <0.2~2.5>x rot <-180~180>deg #L [/ #D] @ <5~80%> }`
     - `keycap` 內：`artisan (space|return|shift|delete) { motif <kind> accent #L [/ #D] resin <0~100%> }`
  2. 耦合彈簧與鄰鍵共振（`effects` 內 `kinematics:`）
     - `kinematics: stiffness (80~600) damping (0.25~1.2) sink (0.5~6)pt ripple (0~100)% tilt (0~8)deg`
  3. 音階聲學（`effects` 內 `sound:`）與晨昏演化（`surface` 內 `circadian:`）
     - `sound: (none|typewriter|mechanical|wood|glass|bubble|retro8bit) pitch (0.7~1.4)x vol (20~100)% bell (off|ding|chime) [scale (off|pentatonic|major|musicBox|kalimba|guzheng|hangDrum)] [attack (none|crispClick|softTick|brassHammer|waterDrop|pluck)] [body (none|woodCavity|porcelain|brassPlate|crystalBowl|hollowBox)]`
     - `circadian: on warmth (0~100)% [dawn #HEX] [noon #HEX] [dusk #HEX] [night #HEX]`
  4. 表面、鍵帽、機關與底紋
     - `surface`：`material: (glass|frosted|matte|enamel|pixel|metal|acrylic|leather|paper|holographic) 0~150%`；`glass: (capsule|wave|cloud) (soft|balanced|vivid)`；`barStyle: capsule|platen|lcd|scroll|liquidIsland`；`shader: (none|liquidGlass|waterRipple|inkDiffusion|filmRelief|iridescentSilk) (0~1.5)x speed (0.1~0.2)x scale (0.4~2.5)x [#L [/ #D]]`（閃爍檢查：內建光效一律寫 speed；強度 1.25x 以下 speed 最多 0.2x，更高時最多 0.18x；省略 speed 等於 1x，會被 E-FLK-002 拒絕）
     - `keycap`：`style: shape (rounded|pill|squircle|bevel|flat|circle|chamfer) rim (none|chrome|double|glow|stitched) profile (flat|concave|convex|pillow) r 0~16 opacity 25~100% shadow 0~100% border 0~2pt press (tint|scale|glow|stepped)`；`sculpt: depth 0~8pt skirt #L [/ #D] light 0~360deg legend (flat|debossed|embossed|glowing) ornament (none|catEars|cornerRivets|scallop|gemFacet) subsurface 0~100%`；`override <target> { fill #HEX [-> #HEX2] [text #HEX] [border #HEX] [glow #HEX] [r 0~16] }`
     - `rigs`（最多 12 個）：`(tapeReel|gaugeDial|eqBars|pendulum|searchlight|turntable|piston|orbitRing) bind (tapCount|wpm|lastKeyXY|combo|tapPulse|time) at X% Y% scale Sx gain Gx #L [/ #D] @ OP%`
     - `effects`：`scene: (none|typewriterRig|clockwork|inkWash|waterPond|constellation|snowfall) Ix react Rx [#L [/ #D]]`；`press: (none|ripple|neonBurst|confetti|spotlight|keyBounce) #L [/ #D] Ix MSms`；`keyLight: (none|waveCross|radialWave|heatmap|barStrike) #L [/ #D] Ix MSms`；`triggers: return (none|carriageSweep|burst|flash) space (none|wideRipple|energyBar)`；`particles: (none|petal|sparkle|snow|heart|star) Dx [#L] / [#D]`；`cats: perched|edges|hidden`
     - `layout` / `type`：`metrics: height (-8~+12)pt gap (2~10)pt / (4~14)pt margin (0~16)pt bottom (0~36)pt`；`row:` 4~7 鍵（必含 `symbols toggleLang space return`）；`marks:` 0~6 個純標點；`font: (system|rounded|serif|mono|pixel) (light|regular|medium|semibold) (auto|alwaysUpper|alwaysLower) scale K% / U% / C%`

【著色器】
- 著色器就是一個普通的 fn，回傳 vec4(r, g, b, alpha)，寫在頂層，再用 use 綁定：
    deckShader @ 38% { use mist }        capShader @ 42% { use glaze }
- 輸入靠「參數名字」決定，從下面挑你要的，順序隨意：
    底板 deckShader：uv: vec2   time: num   accent: vec3
    鍵帽 capShader ：keyUV: vec2   deckUV: vec2   time: num   isUtil: num   keyColor: vec3   accent: vec3
- 著色器函式裡只能用 num / bool / vec2 / vec3 / vec4 / color 和 G 段的數學、輔助、顏色函式；
  不能用 kit.*、scheme、noise、noise2（目前的鍵盤還不支援），亮暗的差別請靠傳進來的 accent。
  for 的上界必須是常數，全部迴圈加起來每個像素不超過 64 次；整個著色器最多用 2 個 for，不要一層層互相呼叫很多函式。
- 頂層 let 不要取名 accent、uv、time（會和著色器的參數撞名）。

【紅線】
1. 不要寫 state / save / on / view / draw.* / time.* / rand.*：這個宿主沒有。想要互動反應，請使用者改用「反應式主題」模板。
2. 插槽裡不能出現 time 或任何會變的值；調色盤只烘一次。
3. 不要寫任何文字、名字、網址、品牌或作品名稱；識別字也不要用品牌或遊戲的名字。
4. 不要模仿系統鍵盤、系統對話框或任何作業系統的介面。
5. 著色器保持低飽和，alpha 建議 ≤ 0.5，不能蓋掉鍵帽上的字。不能閃爍：匯入時會實際取樣檢查，每秒明暗切換超過 3 次會被擋下來。
6. 嚴禁任何色情／擦邊、血腥暴力、自殘、仇恨騷擾、政治／宗教／爭議引戰或冒充真實人物的內容（包含用幾何圖形、著色器或註解暗示）。

【旗艦範例（霧山 · 可調色相）】
```meow
@meow 8.0 for keyboard.theme

params {
  hue: num = 0.48 in 0..1
  peaks: num = 4 in 2..6 step 1
  drift: num = 0.3 in 0.1..0.8
}

let paperL = hsl(hue, 0.28, 0.92)
let paperD = hsl(hue, 0.22, 0.12)
let inkL = hsl(hue, 0.30, 0.15)
let inkD = hsl(hue, 0.20, 0.90)
let pillL = hsl(hue, 0.38, 0.26)
let pillD = hsl(hue, 0.34, 0.62)
let tint = scheme(hsl(hue, 0.38, 0.32), hsl(hue, 0.36, 0.58))

surface {
  material: enamel 72%
  glass: cloud soft
  barStyle: scroll
}

palette light {
  deck: ${paperL} -> ${shade(paperL, -0.06)} @ 180deg
  bar: ${shade(paperL, 0.03)} ink ${inkL} / ${mix(inkL, paperL, 0.35)}
  pill: ${pillL} -> ${shade(pillL, -0.08)} text ${ensureContrast(paperL, pillL, 4.5)}
  keys: ${shade(paperL, 0.04)} util ${shade(paperL, -0.08)} text ${inkL} border ${mix(inkL, paperL, 0.7)} accent ${pillL}
}

palette dark {
  deck: ${paperD} -> ${shade(paperD, -0.04)} @ 180deg
  bar: ${shade(paperD, 0.04)} ink ${inkD} / ${mix(inkD, paperD, 0.4)}
  pill: ${pillD} -> ${shade(pillD, -0.10)} text ${ensureContrast(paperD, pillD, 4.5)}
  keys: ${shade(paperD, 0.08)} util ${shade(paperD, 0.03)} text ${inkD} border ${mix(inkD, paperD, 0.65)} accent ${pillD}
}

keycap {
  style: shape squircle rim double profile concave r 9 opacity 95% shadow 48% border 0.7pt press scale
  sculpt: depth 3.2pt skirt #B7CCC9 / #121D1E light 315deg legend debossed subsurface 55%
  artisan space { motif mountainRange accent #5B8A86 / #7DB3AE resin 82% }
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
    v += sin(uv.x * k + time * drift + cos(uv.y * k * 0.8)) / k
  }
  return vec4(mix(accent, vec3(1.0), 0.2 + 0.2 * v), 0.4)
}

deckShader @ 38% { use mist }

effects {
  popups: on
  press: ripple #6B9E9A / #82B8B3 0.85x 300ms
  sound: glass pitch 1.04x vol 82% bell chime scale guzheng attack pluck body porcelain
  kinematics: stiffness 210 damping 0.52 sink 2.8pt ripple 58% tilt 3.5deg
  cats: perched
}

layout {
  metrics: height +0pt gap 5pt / 9pt margin 5pt bottom 4pt
  row: symbols toggleLang comma space period return
  marks: ， 。 ？ ！ 、
}

type {
  font: serif regular auto scale 100% / 90% / 102%
}
```

請發揮想像力，善用可調參數、圖騰產生器與純數學著色器，為下面的風格需求設計一套 `@meow 8.0` 鍵盤主題：
【我的需求】：
````

範例的檢查筆記（人工）：

| 檢查 | 結果 |
| --- | --- |
| 項目順序 | `params` → `let` → 宣告區塊 → `fn` → 宣告區塊。格式化器的正規順序把 `fn` 排在宣告區塊之後（L§13），這裡 `deckShader` 與 `effects` 在 `fn` 後面；語法上合法，格式化後會重排。範例刻意讓 `use mist` 緊跟在 `mist` 後面，模型比較不會漏掉綁定。是否改成正規順序，等評測數據 |
| 插槽只依賴 `params`、頂層 `let`、產生器索引 | 是（L§8.4 a，`E-SLT-002`） |
| 調色盤單色位置沒有放 `scheme` | 是（`E-SLT-003`）；`${tint}` 只出現在 motif 的 `#L [/ #D]` 位置 |
| motif 數量 | `peaks` ≤ 4 時 `peaks + 1` ≤ 5；`peaks` = 5、6 時不加月相，≤ 6。上限 8（`crates/meowpuut-skin/src/ugc_schema.rs:77`） |
| `mist` 可上 GPU | 純函式、3 次迭代、1 個 `for`，每像素燃料上界約 60（上限 2 000）；`drift` 是 `param`，烘成最多 6 位有效數字的常數（L§10.4）；沒用到 `LEGACY` 不支援的 `energy`／`dark`／`kit.*`／`noise`；`mix(accent, vec3(1.0), 純量)` 是 L§11.1 的混合多載 |
| 頂層 `let` 依賴 `params` | 允許（L§6.1）；沒有用到 `kit.*`／`device.*` |
| 插槽的單位 | `at ${…}%`、`scale ${…}x` 都寫了單位（L§3.1：位置類的插槽必須寫 `%` 或 `x`） |
| 區塊 | 這個範例寫了 `palette light` 與 `palette dark`；只寫一個也合法（L§4.1 的範例 A） |
| 沒有遮蔽 | 頂層沒有叫 `accent`、`uv`、`time` 的名字（L§4 補充規則 9） |
| 對比 | `ensureContrast` 保住藥丸文字；`inkL`（L 0.15）對 `paperL` 系（L ≥ 0.84）、`inkD`（L 0.90）對 `paperD` 系（L ≤ 0.20）目測遠高於 4.5，**沒有計算驗證** |
| `keycap`、`effects`、`layout`、`type` 的行 | 逐字取自現行 6.0 範本（`crates/meowpuut-skin/src/ugc_safety.rs:259-304`） |

---

## 5. 模板 T-REACT：反應式主題

仍然是宿主 `keyboard.theme`、T1。8.0 的鍵盤主題**沒有** CPU 反應層；「反應」只有兩個來源：

1. 既有的宣告式反應（`press`、`keyLight`、`triggers`、`kinematics`、`rigs … bind …`、`scene … react`），和 6.0 相同。
2. 著色器函式的 **GPU 專用輸入**：底板 `hitUV`、`hitAge`、`wpm`、`combo`、`tapCount`；鍵帽 `pressAge`（L§10.2）。這些值只能流到該函式回傳的顏色（L§10.3 的污染規則）。

`energy`、`dark` 兩個輸入要等客戶端支援 `MSL`／`AGSL` 發射目標（L§10.4），所以 v0 模板不教它們。`energy` 也是污染輸入（L§10.3 第 2 版）。

**點擊位置不會久留，這是宿主強制的，不是請模型幫忙。** 最後一次點擊 1000 ms 之後，宿主把 `hitUV` 換成畫面外的座標、`hitAge` 與 `pressAge` 換成很大的數（L§8.6 第 5 點）。第 1 版只在紅線裡請模型「一秒內淡掉」，沒有任何強制；模板現在只是把這件事告訴模型，讓它設計時配合。

模板 = T-THEME 的全文，把【著色器】【紅線】【旗艦範例】和結尾換成下面這幾段。

````text
【著色器（會回應打字的版本）】
- 著色器就是一個普通的 fn，回傳 vec4(r, g, b, alpha)，寫在頂層，再用 use 綁定：
    deckShader @ 40% { use echo }        capShader @ 42% { use glaze }
- 輸入靠「參數名字」決定，從下面挑你要的，順序隨意：
    底板 deckShader：
      uv: vec2        底板座標，左上 (0,0)、右下 (1,1)
      time: num       連續時間（秒）
      accent: vec3    主題重點色
      hitUV: vec2     最近一次敲擊的位置
      hitAge: num     距離最近一次敲擊的秒數（剛敲下去是 0）
      wpm: num        打字熱度 0..1
      combo: num      連擊能量 0..1
      tapCount: num   累計敲擊次數
    鍵帽 capShader：
      keyUV: vec2   deckUV: vec2   time: num   isUtil: num   keyColor: vec3   accent: vec3
      pressAge: num   這顆鍵距離上次被按下的秒數
- hitUV、hitAge、wpm、combo、tapCount、pressAge 只能出現在「被 use 綁定的那個函式」的參數裡，
  可以把值傳給其他純函式，但這個函式本身不能被別的 fn、let 或插槽呼叫。
- 只能用 num / bool / vec2 / vec3 / vec4 / color 和數學、輔助、顏色函式。
  for 的上界必須是常數，每個像素合計不超過 64 次；整個著色器最多 2 個 for。
- 不能用 kit.*、scheme、noise、noise2；不要一層層互相呼叫很多函式（每個像素的運算量有上限）。

【除了著色器，還有這些宣告式的反應可以用】
  press / keyLight / triggers / kinematics（effects 區塊）、scene … react、rigs … bind (tapCount|wpm|lastKeyXY|combo|tapPulse|time)

【紅線】
1. 不要寫 state / save / on / view / draw.* / time.* / rand.*：主題沒有這些。反應只能靠上面兩種方式。
2. 調色盤、版面、字級不能跟著打字變（它們只烘一次）；不要在插槽裡放 time、wpm 之類的值。
3. 敲擊的位置只會保留 1 秒：1 秒後 hitUV 會跑到畫面外、hitAge 變得很大（這是鍵盤強制的）。
   所以漣漪請設計成 1 秒內淡掉（用 exp(-hitAge * k)，k ≥ 3），不要做「最後按的地方一直亮著」的效果。
4. 不閃爍：亮度變化要平滑，不要用 step(…, fract(time * 很大的數))。匯入時會實際取樣檢查，每秒明暗切換超過 3 次會被擋下來。
5. 不要寫任何文字、名字、網址、品牌或作品名稱；不要模仿系統鍵盤或系統介面。
6. 著色器 alpha 建議 ≤ 0.5，不能蓋掉鍵帽上的字。
7. 嚴禁任何色情／擦邊、血腥暴力、自殘、仇恨騷擾、政治／宗教／爭議引戰或冒充真實人物的內容（包含用幾何圖形、著色器或註解暗示）。

【旗艦範例（雨夜回波 · 敲擊漣漪與冰裂鍵帽）】
```meow
@meow 8.0 for keyboard.theme

params {
  calm: num = 0.4 in 0.1..1
}

surface {
  material: glass 64%
  glass: wave balanced
  barStyle: capsule
}

palette light {
  deck: #DDE6F0 -> #C9D6E6 @ 180deg
  bar: #E8EEF6 ink #1B2A3D / #55677F
  pill: #2F4F7A -> #24406A text #F5F9FF
  keys: #EDF2F9 util #D5DFEC text #182536 border #A8B8CE accent #2F4F7A
}

palette dark {
  deck: #111A26 -> #0B121C @ 180deg
  bar: #17212F ink #E3ECF8 / #8C9DB5
  pill: #6E9BD6 -> #5584C2 text #0C141F
  keys: #1E2B3C util #17212F text #E6EEF9 border #36485F accent #7FAAE0
}

keycap {
  style: shape rounded rim glow profile pillow r 10 opacity 92% shadow 40% border 0.6pt press glow
}

rigs {
  eqBars bind wpm at 50% 10% scale 0.9x gain 1.2x #6E9BD6 / #8FB6EA @ 36%
}

fn echo(uv: vec2, time: num, hitUV: vec2, hitAge: num, combo: num, accent: vec3) -> vec4 {
  let d = distance(uv, hitUV)
  let ring = (1.0 - smoothstep(0.0, 0.035, abs(d - hitAge * 0.6))) * exp(-hitAge * 3.0)
  var drizzle = 0.0
  for i in 0..3 {
    let k = 2.0 + i * 1.5
    drizzle += sin(uv.x * k + time * calm + cos(uv.y * k)) / k
  }
  let base = mix(accent, vec3(1.0), 0.25 + 0.15 * drizzle)
  let lift = ring * (0.35 + 0.35 * combo)
  return vec4(base + vec3(lift), 0.30 + 0.25 * ring)
}

fn glaze(keyUV: vec2, deckUV: vec2, pressAge: num, keyColor: vec3, accent: vec3) -> vec4 {
  let p = deckUV * 9.0 + keyUV * 2.4
  let crack = abs(sin(p.x * 3.1 + cos(p.y * 2.7)) * cos(p.y * 2.9 - sin(p.x * 2.3)))
  let vein = 1.0 - smoothstep(0.0, 0.06, crack)
  let sheen = exp(-pressAge * 4.0) * 0.25
  return vec4(mix(keyColor, accent, vein * 0.38) + vec3(sheen), 0.42)
}

deckShader @ 40% { use echo }
capShader @ 42% { use glaze }

effects {
  popups: on
  press: ripple #6E9BD6 / #8FB6EA 0.8x 280ms
  keyLight: radialWave #7FA8D8 / #6390C4 0.7x 480ms
  triggers: return burst space wideRipple
  kinematics: stiffness 230 damping 0.5 sink 2.4pt ripple 60% tilt 3deg
  sound: glass pitch 1.0x vol 78% bell off scale kalimba attack waterDrop body crystalBowl
  cats: perched
}

layout {
  metrics: height +0pt gap 5pt / 9pt margin 5pt bottom 4pt
  row: symbols toggleLang comma space period return
  marks: ， 。 ？ ！ 、
}

type {
  font: rounded regular auto scale 100% / 90% / 102%
}
```

請設計一套會回應打字節奏的 `@meow 8.0` 鍵盤主題：
【我的需求】：
````

範例的檢查筆記（人工）：

| 檢查 | 結果 |
| --- | --- |
| 污染輸入只出現在被 `use` 綁定的函式 | `echo` 用 `hitUV`、`hitAge`、`combo`；`glaze` 用 `pressAge`；兩者都沒有被其他地方呼叫（`E-TNT-001`） |
| 輸入名都在 L§10.2 的清單裡 | 是 |
| 每像素迭代 | `echo` 3 次、`glaze` 0 次；各 ≤ 1 個 `for` |
| `LEGACY` 目標支援 | 沒用 `energy`、`dark`（`E-SHD-006`）。輸出位元組數 ≤ 4096 目測沒問題，**未實際發射** |
| 向量 × 純量 | `deckUV * 9.0 + keyUV * 2.4` 用了廣播（L§5 第 2 版明定合法；出貨中的 6.0 範例也是這樣寫的）。第 1 版的模板要模型避開它，那一行已刪 |
| 每像素燃料上界 | `echo` 約 90、`glaze` 約 60，遠低於 2 000 |
| 閃爍 | 沒有 `fract(time * 大數)` 之類的硬切；匯入時的取樣檢查（L§16.4a）預期通過，**未實際取樣** |
| `exp(-hitAge * 3.0)` | `unary = ["-"] postfix`，解析成 `(-hitAge) * 3.0`，合法；1 秒時剩 5%，配合宿主的 1000 ms 歸零 |
| 宣告行 | `rigs` 行依現行模板的格式（`crates/meowpuut-skin/src/ugc_safety.rs:229`）；其他行取自或仿照現行範本 |

---

## 6. 模板 T-CANVAS：畫布程式

宿主 `keyboard.canvas`，最高 T2。規範在 `CANVAS.md`：使用者透過專用控制項進入畫布模式；宿主保留上方橫條與底列（退出、標示、暫停、檢舉、地球鍵），三排字母鍵的位置變成一塊 320 × 160 的畫布。

### 6.1 模板全文

````text
【關於喵撲輸入法（Meowpuut）的畫布模式】
喵撲輸入法是一款離線的中英日輸入法，候選列上住著兩隻小貓（米米莫與 Momo）。
使用者可以主動把鍵盤的字母區切換成一塊「畫布」，在上面跑一段用 {{LANG_NAME}} 寫的小程式：一個單鍵小遊戲、一台小樂器、一塊會動的塗鴉板。
畫布模式裡沒有打字：你的程式只會知道「哪個位置被按下、放開」和手指的座標，不會知道任何字。

【你的任務】
請依照最下面的需求，寫出「一份」合法的 `@meow 8.0` 畫布程式。內容必須是你原創的。
你可以先用兩三句話說明玩法；腳本必須完整放在最後一個 ```meow 區塊裡，區塊後面不要再寫東西。

{{CARD}}

【這個宿主給你的東西：keyboard.canvas】
- 第一行寫：`@meow 8.0 for keyboard.canvas`
- cart 區塊：
    cart {
      rate: 30        // 每秒 tick 次數，寫 30
      pads: one       // none | one | two | keys，見下
    }
- 畫布固定是 320 × 160 個單位，原點在左上，x 向右、y 向下。box.w 是 320，box.h 是 160。
- 按鍵（pad）是「位置」，沒有字母：
    one   整塊畫布是一顆鍵（單鍵遊戲用這個）
    two   左半、右半各一顆（0 是左，1 是右）
    keys  26 顆，排成三排 10 / 9 / 7，像鍵盤的字母區但沒有字；適合樂器或把鍵位當地形
    none  沒有鍵，只用手指的座標
- 事件：on start、on tick、on pause、on resume，加上
    on press(p) { … }      某顆鍵被按下。p.index 第幾顆、p.row 第幾排、p.col 排內第幾顆、p.id 第幾根手指（0–3）、p.x p.y
    on release(p) { … }    放開。p.held 是按住的秒數
    on touch(t) { … }      手指的 down / move / up。t.phase、t.x、t.y、t.id
  查詢：pad.count  pad.down(i)  pad.held(i)  pad.rect(i)（有 .x .y .w .h）  pad.center(i)  pad.row(i)  pad.col(i)  pad.at(x, y)
- 時間：time.dt（每格的秒數）、time.t（總秒數）、time.tick（格數）、time.every(秒)（每隔這麼久為 true 一次）
  也有 clock.hour、clock.minute、date.month、date.day、date.weekday、date.dayOfYear（分鐘精度）。
- 亂數（只能在 on 裡）：rand.next()  rand.range(lo, hi)  rand.int(lo, hi)  rand.chance(p)
- 存檔：save { best: num = 0 }，最多 16 個 num / bool，只存在這台裝置。
- 聲音與震動（只能在 on 裡）：
    sfx.play("pop")                       可用：{{SFX_TABLE}}
    sfx.note(音級, {scale: "pentatonic", voice: "kalimba", octave: 0})     // 樂器用；整份腳本最多用 2 種 voice / scale 的組合
    haptic.tap("light")                   可用："light" | "medium" | "heavy"
  使用者可能關掉聲音，所以玩法不能只靠聲音。
- 繪圖（只能在 view 裡）。參數順序永遠是「位置大小 → 顏色 → 選項」：
{{DRAW_TABLE}}
- 小貓：誰 = "mimimo" | "momo"；姿勢 = {{CAT_TABLE}}
- 圖示：{{ICON_TABLE}}
- 片語（已經翻好三種語言，直接當 draw.text 的第一個參數）：{{PHRASES}}
- 顏色請用 kit.*（kit.deck 當背景、kit.ink 當前景、kit.accent 當重點），畫面才會跟使用者的主題一致。
- 預算（超過就會被擋下來或少畫，請寫得精簡）：
    state 合計 1024 格（一個 num 佔 1 格，color 佔 4 格，list<T, N> 佔 1 + N × T 的格數）
    每格 view 最多 384 個繪圖指令、96 個字；畫面被重複塗滿最多約 6 層（先畫重要的，裝飾放最後）
    整份腳本不要超過 250 行。

【紅線】
1. 這裡不能自己寫字：不能畫任何你自己打的字母、中文或句子。數字用 draw.number(n, x, y, {…})；
   要顯示詞語只能用上面列出的片語（draw.text(L.tapToStart, …)）；其他提示請用圖形、小貓的姿勢或顏色變化。
   fmt 的樣板裡也只能有數字格式和 `: / . , - + % x`。
2. 內容必須原創。不要使用任何現有遊戲、品牌、角色的名字、美術或關卡設計；變數和函式名也不要用它們。
   主角請用米米莫與 Momo。
3. 不要畫任何看起來像鍵盤按鍵、字母鍵、系統對話框、密碼輸入框、通知或狀態列的東西；不要畫條碼或 QR。
4. 不要快速閃爍（任何一大塊區域每秒明暗切換不能超過 3 次；超過的畫面會被鍵盤擋住不顯示）。
5. 沒有網路、檔案、剪貼簿，也不知道使用者打過什麼字。不要試著讀它們。
6. 邏輯全部放在 on（改 state），畫圖全部放在 view（只讀 state）。view 裡不能用 rand。
7. 運動一律寫「每秒速度 × time.dt」。不要遞迴；迴圈優先用 for，要用 while 就確定它會結束。
8. 清單要宣告容量（list<Gate, 4>），並在物件離開畫面時 remove 掉。
9. view 的最後寫一行 a11y(L.某個片語, {value: 數字})，給看不到畫面的人。
10. 嚴禁任何色情／擦邊、血腥暴力、自殘、仇恨騷擾、政治／宗教／爭議引戰或冒充真實人物的內容（包含用 sprite 像素格、幾何圖形或註解拼湊）。

【旗艦範例（坐墊疊疊樂 · 單鍵）】
一塊坐墊在上方左右滑動，按一下把它放下；和下面那層重疊的部分留下來，沒疊到就結束。越疊越窄、越來越快。米米莫坐在塔頂，Momo 在旁邊看。
```meow
@meow 8.0 for keyboard.canvas

cart {
  needs: cats draw haptic kit pads save sfx time
  rate: 30
  pads: one
}

struct Layer { x: num, w: num }

let W = 320
let H = 160
let ROW_H = 14
let FLOOR = 150
let START_W = 120

save { best: num = 0 }

state {
  phase: "ready" | "play" | "over" = "ready"
  x: num = 0
  w: num = 120
  dir: num = 1
  speed: num = 110
  score: num = 0
  tower: list<Layer, 6>
}

fn reset() {
  state.phase = "ready"
  state.x = 0
  state.w = START_W
  state.dir = 1
  state.speed = 110
  state.score = 0
  state.tower.clear()
  state.tower.push({x: (W - START_W) / 2, w: START_W})
}

on start { reset() }

on press(p) {
  if state.phase == "over" {
    reset()
    return
  }
  if state.phase == "ready" {
    state.phase = "play"
    return
  }
  let top = state.tower[len(state.tower) - 1]
  let left = max(state.x, top.x)
  let right = min(state.x + state.w, top.x + top.w)
  if right - left < 4 {
    state.phase = "over"
    if state.score > save.best { save.best = state.score }
    sfx.play("thud")
    return
  }
  if len(state.tower) >= 6 { state.tower.removeAt(0) }
  state.tower.push({x: left, w: right - left})
  state.w = right - left
  state.score += 1
  state.speed = min(110 + state.score * 8, 260)
  sfx.play("pop")
  haptic.tap("light")
}

on tick {
  if state.phase != "play" { return }
  state.x += state.dir * state.speed * time.dt
  if state.x < 0 {
    state.x = 0
    state.dir = 1
  }
  if state.x + state.w > W {
    state.x = W - state.w
    state.dir = -1
  }
}

view {
  draw.clear(kit.deck)
  draw.rect(0, FLOOR, W, H - FLOOR, kit.deck2)
  var n = 0
  for l in state.tower {
    draw.rrect(l.x, FLOOR - (n + 1) * ROW_H, l.w, ROW_H - 2, 5, n % 2 == 0 ? kit.pill : kit.accent2)
    n += 1
  }
  if state.phase == "play" {
    draw.rrect(state.x, FLOOR - (n + 1) * ROW_H - 6, state.w, ROW_H - 2, 5, kit.accent)
  }
  let top = state.tower[max(len(state.tower) - 1, 0)]
  draw.cat("mimimo", state.phase == "over" ? "tumble" : "sit", top.x + top.w / 2, FLOOR - n * ROW_H - 12, 22)
  draw.cat("momo", state.score > 0 && state.score >= save.best ? "cheer" : "peek", 24, FLOOR - 10, 18)
  draw.number(state.score, W - 16, 20, {size: 18, color: kit.ink, align: "right"})
  if state.phase == "ready" {
    draw.text(L.tapToStart, W / 2, 40, {size: 12, color: kit.inkSoft, align: "center"})
  }
  if state.phase == "over" {
    draw.text(L.tapToRetry, W / 2, 40, {size: 12, color: kit.inkSoft, align: "center"})
    draw.text(L.best, W / 2 - 4, 58, {size: 11, color: kit.inkSoft, align: "right"})
    draw.number(save.best, W / 2 + 4, 58, {size: 12, color: kit.ink})
  }
  a11y(L.score, {value: state.score})
}
```

請為下面的需求寫一個原創的 `@meow 8.0` 畫布程式：
【我的需求】：
````

### 6.2 插槽的內容（抄自 `H§3`、`C§9.2`）

`{{DRAW_TABLE}}`：

````text
    draw.clear(顏色)
    draw.rect(x, y, w, h, 顏色)             draw.rrect(x, y, w, h, 圓角, 顏色)
    draw.circle(cx, cy, r, 顏色)            draw.ellipse(cx, cy, rx, ry, 顏色)
    draw.tri(x0, y0, x1, y1, x2, y2, 顏色)   draw.poly([vec2(…), …], 顏色)          // 最多 16 個點
    draw.line(x0, y0, x1, y1, 顏色, {width: 1})
    draw.arc(cx, cy, r, 起始角, 結束角, 顏色, {width: 1})                          // 只有線
    填色形狀的最後可以加選項：{outline: 2}（只畫外框）、{to: 顏色2, angle: 90deg}（漸層）
    draw.number(n, x, y, {size: 12, color: kit.ink, align: "left", weight: "regular"})   // align: left | center | right；weight: regular | bold
    draw.text(t, x, y, {同上})               // t 只能是 fmt(…) 的結果或片語 L.名字
    draw.sprite(名字, cx, cy, {scale: 1, rot: 0, flipX: false})
    draw.cat(誰, 姿勢, cx, cy, 大小, {rot: 0, flipX: false})
    draw.icon(圖示, cx, cy, 大小, 顏色)
    draw.push() 和 draw.pop() 之間才能用：draw.translate(dx, dy) draw.rotate(a) draw.scale(sx, sy) draw.alpha(a) draw.clip(x, y, w, h)
    a11y(t, {value: n})                     // 給螢幕閱讀器的一句描述，每個 view 寫一次
````

`{{CAT_TABLE}}`：`"sit" | "walk" | "run" | "sleep" | "loaf" | "stretch" | "blink" | "puff" | "glide" | "tumble" | "cheer" | "sad" | "peek"`

`{{ICON_TABLE}}`：`"phone" "mail" "camera" "music" "map" "clock" "calendar" "photos" "settings" "browser" "messages" "notes" "weather" "wallet" "files" "video" "game" "book" "paw" "fish" "heart" "star" "moon" "sun" "bolt" "leaf" "cloud" "drop" "zzz" "note" "flag"`

`{{SFX_TABLE}}`：`"pop" | "chime" | "thud" | "drip" | "tock"`

`{{PHRASES}}`：`L.ready L.tapToStart L.tapToRetry L.go L.paused L.gameOver L.win L.score L.best L.level L.new L.playAnyKey L.drawHere L.battery L.charging L.focus L.rest L.done L.today L.cat`

需要 sprite 的宿主，在宿主規則後面再加這一段：

````text
- 小圖（sprite）：自己畫的點陣圖，寫在頂層，再用 draw.sprite(snack, x, y, {scale: 2}) 畫出來。
    sprite snack 7x5 [kit.accent, kit.deck] {
      .11..1.
      1111.11
      1211111
      1111.11
      .11..1.
    }
  最大 16x16、最多 16 個；. 是透明，1~7 是方括號裡第幾個顏色；顏色只能是 kit.*；尺寸寫成 寬x高，中間不要空白。
````

這些表都是 `HostProfile` 的投影，出貨時由 `mpl_prompt` 產生；手抄的這一份只是 v0 的黃金輸出。第 1 版在這裡只有六個動詞，其餘標成「未定」，而且把 `draw.line` 猜成 `(x0, y0, x1, y1, width, color)`，和 `H§3.1` 的「幾何 → 顏色 → 選項」相反；已全部改成抄 `H§3.1`。

### 6.3 範例的檢查筆記（人工）

| 檢查 | 結果 |
| --- | --- |
| 玩法 | 「滑動、放下、保留重疊」的堆疊類。第 1 版的旗艦範例是「按一下上升、穿過缺口」，和 `LANGUAGE.md` §4.4、`CANVAS.md` §17.1、`HOSTS.md` §7.9、`README.md` 的範例是同一種機制；一份提示只有一個範例，模型會照它的結構寫，所以換成不同機制的 |
| 項目順序 | `cart` → `struct` → `let` → `save` → `state` → `fn` → `on` → `view`，符合 L§13 |
| `needs` | `cats draw haptic kit pads save sfx time`，已排序；沒有用 `rand`，所以沒有列 |
| 效果 | `reset` 是 `acts`（只被 `on` 呼叫）；`view` 只讀 `state` 與 `save` |
| 值語意 | `let top = state.tower[…]` 是唯讀的複本，只讀它的欄位（L§5.1）；`view` 裡的 `var n` 是區域變數，不是寫狀態 |
| 清單 | `removeAt`、`push` 都不在迭代同一個清單的迴圈裡（`E-MUT-004`）；`reset` 之後塔至少有一層，所以 `len(…) - 1` ≥ 0；`view` 裡另外用 `max(…, 0)` 保底（越界讀取本來也只會得到零值） |
| 狀態格數 | 1 + 5 + (1 + 6 × 2) = 19 格，預算 1024 |
| 繪圖指令（靜態上界） | 清除 1 + 地面 1 + 塔 6 + 滑動中的坐墊 1 + 貓 2 + 分數 1 + 待機提示 1 + 結算 3 + `a11y` 1 = 17，預算 384 |
| 文字 | 只有 `draw.number` 與片語 `L.tapToStart`、`L.tapToRetry`、`L.best`、`L.score`；沒有自己寫的字（`E-CAP-003`） |
| 列舉 | 姿勢 `tumble sit cheer peek`、音色 `thud pop`、觸覺 `light` 都在 `H§3.3`／`C§9.2` 的表裡 |
| `a11y` | 一次，帶 `value` |
| 原創性 | 名稱、角色、美術描述皆為原創，沒有引用任何既有作品 |

---

## 7. 模板 T-DECO：通用 Nyadeco（喵扮）元件

一份模板服務所有 `deco.*` 宿主。差別只在兩個插槽：`{{HOST_RULES}}`（這個宿主有什麼）和 `{{KIT_BLOCK}}`（使用者這套佈景的 token）。

### 7.1 kit 插槽

Nyadeco 的元件是**各自分開產生**的；它們之所以看起來是一套，是因為都只引用 `kit.*` 角色名，不寫死顏色（L§9.3）。所以：

- `{{KIT_BLOCK}}` 由 app 填入使用者目前的 `kit.meow` 內容，印成一個 `kit { }` 區塊。模型被要求**原樣照抄**到腳本裡當後備值。
- 實際執行時的解析順序是：作用中的 kit → 元件自己的 `kit { }` → 內建預設（L§9.3）。所以模型就算抄錯，使用者的 kit 仍然優先。
- 沒有 kit 的使用者，app 填內建預設（下方範例中的值是示意，不是固定值）。
- `kit { }` 裡只能出現 L§9.3 表裡的名字，值用宣告層語法（`#亮 / #暗`、`18pt`）。
- **這條紀律有檢查器在看。** `kit { }` 之外的顏色字面量、寫死的圓角與線寬會得到警告 `W-KIT-002`（L§9.3）；「kit 遵循率」是 §11 的評測指標。第 1 版只有模板裡的一句話，沒有任何檢查。
- kit 只管顏色、圓角、線寬、字型。間距與字級比例沒有 token，各自產生的元件在版面節奏上不會自動一致（L§9.3 寫明這是已知限制）。

### 7.2 `{{HOST_RULES}}`

由 `HostProfile` 產生。下面是七個宿主的 v0 文字，內容抄自 `HOSTS.md` §8–§14。每一段後面都接同一份 `{{DRAW_TABLE}}`、`{{CAT_TABLE}}`、`{{ICON_TABLE}}`、`{{PHRASES}}`（§6.2），這裡不重複。

````text
【這個宿主給你的東西：deco.widget（桌面小工具）】
- 第一行寫：`@meow 8.0 for deco.widget`
- cart 區塊：
    cart {
      sizes: small medium   // 支援哪些尺寸：small | medium | large
      refresh: 30min        // 5min | 15min | 30min | 60min | 180min | daily
    }
- 小工具「不會現場跑程式」：系統在幾個時間點各畫一次，中間不會動。
  所以這裡沒有 state、save、on、time、rand。view 只能看「那個時間點的資料」來畫。
- 每個尺寸寫一個 view：`view small { … }`、`view medium { … }`。畫布大小是 box.w × box.h（單位 pt），請用比例定位。
- 可以讀的資料：clock.hour  clock.minute  clock.dayFrac  date.year  date.month  date.day  date.weekday（1 是星期一）  date.dayOfYear
                battery.level（0..1，每 5% 一階）  battery.charging
- 會自己走的三個元件（只有它們在兩次重畫之間是準的）：
    draw.clock(x, y, {size, color, align, weight, format: "hm" | "h" | "m" | "weekday" | "monthDay"})
    draw.timer(x, y, {until: clock.at(時, 分), size, color, align})
    draw.progress(x, y, w, h, 顏色, {from: clock.at(時, 分), until: clock.at(時, 分)})
- 這裡可以寫少量文字：draw.text("今天", x, y, {…})。
- 預算：每個 view 最多 256 個繪圖指令、256 個字。
````

````text
【這個宿主給你的東西：deco.island（動態島／即時動態）】
- 第一行寫：`@meow 8.0 for deco.island`
- cart 區塊：
    cart {
      session: focus          // 這是哪一種有始有終的活動：focus | countdown | charge | outing
      states: focus rest done // 最多 6 個狀態名，自己取
      steps: 4                // 1–8，例如番茄鐘的輪數
    }
- 必須寫五個 view，一個都不能少：compactLeading、compactTrailing、minimal、expanded、lock。
  島上的背景永遠是黑色；compact 和 minimal 很小（約 52×37 和 37×37，也可能只有 28×28），請用 box.w、box.h 的比例定位。
- 不會現場跑程式：沒有 state、save、on、time、rand。
- 可以讀的資料：session.state（就是你在 states 寫的那幾個字）  session.step（0 起算）  session.steps  session.minutes
                session.startedAt  session.endsAt  加上 clock.*、date.*、battery.*
- 會隨時間變的東西只能用這兩個：
    draw.timer(x, y, {until: session.endsAt, size, color, align, baseline})
    draw.progress(x, y, w, h, 顏色, {from: session.startedAt, until: session.endsAt})
  session.step 只有在使用者按「下一步」時才會變，不會自己前進。
- 可以寫少量文字，但請優先用片語（L.focus、L.rest、L.done）。
- compact / minimal 裡不要畫橘色或綠色的小圓點（會被當成模仿系統的相機／麥克風指示燈而被擋下）。
- 預算：每個 view 最多 96 個繪圖指令、64 個字。
````

````text
【這個宿主給你的東西：deco.lock（鎖定畫面小工具）】
- 第一行寫：`@meow 8.0 for deco.lock`
- cart 區塊：
    cart {
      sizes: circular rectangular   // circular（約 72×72）| rectangular（約 160×72）
      refresh: 60min
    }
- 每個尺寸寫一個 view：`view circular { … }`、`view rectangular { … }`。用 box.w、box.h 的比例定位。
- 鎖定畫面會把顏色去掉，只留深淺：請只用 kit.ink 加不同的透明度做層次，不要靠顏色區分。
- 不會現場跑程式：沒有 state、save、on、time、rand。資料和 deco.widget 相同（clock.*、date.*、battery.*）。
- 現在時間用 draw.clock；倒數用 draw.timer。
- 預算：每個 view 最多 128 個繪圖指令、128 個字。
````

````text
【這個宿主給你的東西：deco.icon（圖示風格）】
- 第一行寫：`@meow 8.0 for deco.icon`
- 你寫的是「一種風格」，會套到很多個圖示上。做法是宣告一個叫 glyph 的參數，列出要支援的圖示：
    params { glyph: "phone" | "mail" | "camera" | "music" | "map" | "notes" = "phone" }
  然後在 view 裡用 draw.icon(glyph, 54, 54, 40, kit.ink) 把它畫出來。glyph 最多 32 個，只能從圖示表裡選。
- 只有一個 view：`view { … }`。畫布固定 108 × 108，重要的東西放在中央 66 × 66。
- 第一個畫滿整張的指令會被當成背景。
- 不會現場跑程式；圖示只烘一次，所以不要用 clock、date、battery。圖示上不要寫字。
- 預算：512 個繪圖指令、16 個字。
````

````text
【這個宿主給你的東西：deco.wallpaper（動態桌布）】
- 第一行寫：`@meow 8.0 for deco.wallpaper`
- cart 區塊：
    cart {
      rate: 12        // 每秒 tick 次數：12 | 24 | 30。桌布請用 12
      poster: 60      // 靜態版本要先跑幾格再拍照（0–300）
    }
- 這是會動的：有 state、on start、on tick、on pause、on resume、view，有 time.* 和 rand.*（rand 只能在 on 裡）。
  在 iPhone 上它會變成一張靜態圖（跑完 poster 格之後的那一格），所以那一格要好看。
- 只有一個 view：`view { … }`。畫布是整個螢幕，大小是 box.w × box.h，請用比例定位。
- 可以讀：clock.*、date.*、battery.*。可以用 save { }（最多 16 個數字）。
- 這裡「不能寫字」：沒有自由文字。只能用 draw.number、fmt 的數字樣板、片語 L.*。鎖定畫面上連這些也不會顯示。
- 沒有觸控、沒有聲音。
- 預算：state 512 格；每格 view 最多 384 個繪圖指令、64 個字；畫面被重複塗滿最多約 6 層。不能閃爍。
````

````text
【這個宿主給你的東西：deco.charge（充電畫面）】
- 第一行寫：`@meow 8.0 for deco.charge`
- cart 區塊：cart { rate: 24  poster: 48 }
- 接上電源時播放大約 12 秒。會動：有 state、on start、on tick、view、time.*、rand.*。
- 主角是電量：battery.level（0..1）和 battery.charging。也可以讀 clock.*、date.*，可以用 save { }。
- 只有一個 view。畫布是整個螢幕（box.w × box.h），請用比例定位。
- 不能寫字：百分比請用 draw.text(fmt("{}%", round(battery.level * 100)), …)；詞語只能用片語 L.charging 這類。
- 沒有觸控、沒有聲音。預算同 deco.wallpaper。
````

````text
【這個宿主給你的東西：deco.pet（桌寵）】
- 第一行寫：`@meow 8.0 for deco.pet`
- cart 區塊：cart { rate: 12  poster: 36  entries: 6 }      // entries：靜態版本要拍幾張姿勢（1–8）
- 桌寵住在螢幕底部一條「寵物帶」裡：寬 box.w（螢幕寬）、高 box.h（120）。畫不到帶子外面。
- 會動：有 state、on start、on tick、view、time.*、rand.*。可以讀 clock.*（決定作息）、date.*、battery.*。
- 可以記事：save { }，最多 16 個數字。
- 摸得到（只有部分手機）：on touch(t) { … } 在使用者點到寵物帶時觸發，只有「點一下」，t.x、t.y 是位置。
  沒有這個事件時桌寵也要照常好看。
- on 裡讀不到 box.*，所以位置請存成 0..1 的比例，在 view 裡再乘 box.w。
- 不能寫字（同 deco.wallpaper）。沒有聲音。
- 預算：state 512 格；每格 view 最多 384 個繪圖指令。
````

需要 `sprite` 的宿主另加 §6.2 的 sprite 段。

**出貨條件：** 每個宿主的規則段要在 §11 的評測裡達到門檻，才隨那個宿主出貨（`LANGUAGE.md` §19 的 L3a、L3b、L4b）。第 1 版只有小工具一段，其餘六個宿主沒有提示、沒有預設心願、沒有評測，等於「每個 Nyadeco 元件都由外部 AI 產生」只做到七分之一。

### 7.3 模板全文

````text
【關於 Nyadeco（喵扮）】
Nyadeco（喵扮）是喵撲家族的手機佈置工具。一套佈景由好幾個「元件」組成：桌布、小工具、動態島、鎖定畫面、圖示、充電動畫、桌寵。
每個元件是一份獨立的 {{LANG_NAME}} 腳本，各自產生；它們共用同一組「kit 色票」，所以擺在一起會是一套。
你現在只負責其中「一個」元件。

【你的任務】
請依照最下面的需求，為宿主 `{{HOST}}` 寫出「一份」合法的 `@meow 8.0` 元件腳本。
你可以先用兩三句話說明構想；腳本必須完整放在最後一個 ```meow 區塊裡，區塊後面不要再寫東西。

{{CARD}}

{{HOST_RULES}}

【這套佈景的 kit 色票】
下面是使用者這套佈景的色票。請把這個區塊「原樣」放進你的腳本（放在 cart 後面），
然後在程式裡一律用 kit.deck、kit.ink、kit.accent… 取色。
{{KIT_BLOCK}}

【紅線】
1. 顏色只從 kit.* 來。除了上面那個 kit 區塊，腳本裡不要出現任何 # 顏色（寫了會被標記）。
   需要變化就用 alpha(kit.ink, 0.3)、shade(kit.accent, -0.1)、mix(kit.deck, kit.accent, 0.2)。
2. 圓角用 kit.radius，線寬用 kit.stroke，不要自己發明數字。
3. 文字要少：能用數字就用數字，能用片語（L.*）就用片語，它們已經翻好中英日三種語言。
   宿主允許自由文字時，每段最多 24 個字、整份最多 16 段，請用和下面「我的需求」相同的語言寫；
   不要寫名字、網址、帳號、電話、品牌或作品名稱，不要用表情符號，不要把一句話拆成好幾段來拼。
4. 不要模仿系統介面：不要畫假的通知、假的電量圖示列、假的時間列、假的鎖定畫面時鐘、假的按鈕或對話框；不要畫條碼或 QR。
5. 不要假設有網路、位置、行事曆、天氣、步數、音樂資訊：這些都沒有。只用上面列出的資料。
6. 文字和背景的對比要夠：沒把握就用 ensureContrast(kit.ink, 背景色, 4.5)。
7. 內容必須原創，不使用任何現有作品、品牌、角色的名字或美術。小貓請用米米莫與 Momo。
8. 「不會現場跑程式」的宿主（小工具、動態島、鎖定畫面）：現在幾點只能用 draw.clock，倒數用 draw.timer，進度用 draw.progress。
   不要用 clock.hour 和 clock.minute 自己拼出時間，那樣畫出來的分鐘會停住不動。
   clock.hour 只適合拿來決定「白天還是晚上」這種粗的事。
9. view 的最後寫一行 a11y(…)，用片語加數字描述畫面：a11y(L.battery, {value: 80})。
10. 嚴禁任何色情／擦邊、血腥暴力、自殘、仇恨騷擾、政治／宗教／爭議引戰或冒充真實人物的內容（包含用 sprite 像素格、幾何圖形、文字或註解拼湊）。

【旗艦範例（deco.widget · 晨昏電量錶）】
```meow
@meow 8.0 for deco.widget

cart {
  needs: battery cats clock draw kit
  sizes: small
  refresh: 30min
}

kit {
  deck: #F6F1E7 / #1B1F24
  deck2: #EDE5D6 / #12161B
  ink: #2B2A28 / #ECE7DC
  accent: #D98E5F / #F0A878
  radius: 18pt
}

params {
  pips: num = 5 in 3..8 step 1
}

fn pipColor(i: num, level: num) -> color {
  return level > (i + 0.5) / pips ? kit.accent : alpha(kit.ink, 0.25)
}

view small {
  let night = clock.hour < 6 || clock.hour >= 19
  draw.rrect(0, 0, box.w, box.h, kit.radius, night ? kit.deck2 : kit.deck)
  let spacing = (box.w - 28) / pips
  for i in 0..pips {
    draw.circle(14 + spacing * (i + 0.5), 22, 3.5, pipColor(i, battery.level))
  }
  draw.clock(14, box.h - 18, {size: 24, color: kit.ink})
  draw.cat("momo", night ? "sleep" : "loaf", box.w - 26, box.h - 24, 22)
  a11y(L.battery, {value: round(battery.level * 100)})
}
```

請為下面的需求寫一個 `{{HOST}}` 元件：
【我的需求】：
````

範例的檢查筆記（人工）：

| 檢查 | 結果 |
| --- | --- |
| 以 L§4.3 範例 C 為底 | 是。新增：`params`、純函式、晝夜切換、Momo |
| 項目順序 | `cart` → `kit` → `params` → `fn` → `view`，符合 L§13 |
| `needs` | `battery cats clock draw kit`，已排序；沒有自由文字，所以沒有 `text` |
| `kit { }` 的名字 | `deck`、`deck2`、`ink`、`accent`、`radius`，都在 L§9.3 的表裡 |
| `pipColor` | `pure`（讀 `kit.*` 與 `params` 不算副作用，L§6.2）；`level > (i + 0.5) / pips ? a : b` 中比較的優先權高於 `? :` |
| 迴圈上界 | `0..pips`，`pips` 是有範圍的 `param`，以 8 計（L§6.3） |
| 沒有 `state`／`on`／`time`／`rand` | 是（T1，`BakeViews`） |
| 現在時間 | 用 `draw.clock`（`H§3.2`），不是 `fmt` 加 `clock.hour`／`clock.minute`。第 1 版的這個範例和 `LANGUAGE.md` 範例 C 都用後者，畫出來的分鐘會停住，是 `HOSTS.md` 明說不要做的事；兩處都已改 |
| `clock.hour` | 只用來決定晝夜，半小時的誤差無所謂 |
| 新鮮度 | F3（讀了 `battery`）；晝夜一天變兩次，預烘 7 天去重後每種外觀一天只有 2 份清單 |
| 腳本內的 `#` 顏色 | 只在 `kit { }` 裡；圓角用 `kit.radius`；沒有 `W-KIT-002` |
| 姿勢 | `"sleep"`、`"loaf"` 在 `H§3.3` 的表裡 |
| `a11y` | 一次，`L.battery` 加 `value`，三種語言都對 |

---

## 8. 修復提示模板

### 8.1 流程

1. 匯入失敗，或 Studio 的 lint 建置在預覽時記到軟性錯誤／執行期錯誤。
2. Studio 顯示診斷（在地化說明包在英文原文外面），並提供「複製修復提示」按鈕（L§12.2）。
3. 使用者把修復提示貼回**同一個** AI 對話。
4. AI 回傳完整腳本，使用者貼回 Studio。
5. 第二輪仍失敗：Studio 再給一次修復提示，並加上 §8.4 的「簡化」段落。
6. 第三輪仍失敗：不再產生修復提示，改顯示「這個願望可能太複雜了」，建議換一個預設心願或拆小。理由：修復的收益集中在前兩輪（未驗證）。

今天的 Studio 在任何失敗時只顯示一句「wer…看不懂這串配方」，核心回傳的代碼和細節沒有任何介面呈現。修復提示是這個弱點的直接修補。

### 8.2 模板全文

````text
【修復任務】
下面是一份 {{LANG_NAME}}（`@meow 8.0`）腳本，以及檢查器回報的問題。
請只修正被指出的問題，其餘保持不變：不要改名、不要重新排版、不要順手重寫沒有問題的部分。
修好之後，在「一個」```meow 區塊裡回傳「完整」的腳本（不要只給片段，不要用「其餘不變」省略）。

【和這些問題有關的規則】
{{CARD_SLICES}}

【檢查器回報（英文原文；每一則的 fix 行就是建議的改法）】
{{DIAGNOSTICS}}

【預覽時觀察到的問題（沒有就略過）】
{{RUNTIME_NOTES}}

【目前的腳本】
```meow
{{SOURCE}}
```
````

| 插槽 | 內容 | 上限 |
| --- | --- | --- |
| `{{SOURCE}}` | **格式化後**的腳本（`mpl_format`）。腳本連解析都失敗時用原文 | 32 KiB |
| `{{DIAGNOSTICS}}` | L§12.1 格式的診斷，原樣貼上（若超過上限，尾端附省略筆數 `Report::dropped`） | 10 則（L§3.4；`N-NRM` 紀錄另計上限 32 則且不入修復提示） |
| `{{RUNTIME_NOTES}}` | Studio lint 的 `W-RUN-001`／`002`／`003`（含行號與次數）、`R-FUEL`／`R-DRAW`／`R-AREA`（含量測值與預算） | 6 則 |
| `{{CARD_SLICES}}` | 依 §8.3 選出的語法卡段落，去重 | 3 段 |

行號對的是 `{{SOURCE}}` 裡的那一份文字，所以診斷必須在格式化**之後**重新產生，否則行號會對不上。

### 8.3 診斷代碼 → 語法卡段落

| 代碼類別 | 附上的語法卡段落 | 額外一句 |
| --- | --- | --- |
| `E-LEX-*`、`E-SYN-*` | A、D、I | — |
| `E-SYN-002` | A | 「這個語言用 { } 分區塊，縮排沒有意義。」 |
| `E-SYN-003`，且錯誤位置在檔尾 | A | 改用 §8.5 的「續寫」變體 |
| `E-NAM-*` | C、H | — |
| `E-NAM-004` | C | 「state 和 save 的欄位，讀寫都要帶前綴。」 |
| `E-TYP-*` | B、G | — |
| `E-TYP-007` | B、G | 「字串不能相加；要把數字變成文字用 fmt。」 |
| `E-MUT-*` | D、E | — |
| `E-EFF-*` | F | 「邏輯放 on，畫圖放 view。」 |
| `E-EFF-006`、`E-EFF-007` | 宿主的繪圖表 | 「變換要包在 draw.push() 和 draw.pop() 之間，而且要成對。」 |
| `E-REC-001`、`E-BND-*`、`E-TIR-003` | A、D | 「沒有 loop、match、import 和遞迴；`for` 的上界要是常數，`while` 要確定會結束。」 |
| `E-TIR-001`、`E-TIR-002`、`E-TIR-004`、`E-CAP-*`、`E-CRT-001` | 該宿主的 `HOST_RULES` | — |
| `E-CAP-003` | 宿主的紅線第 1 條 | — |
| `E-KIT-001`、`E-SPR-*` | H、`sprite` 說明 | — |
| `E-SLT-*`、`E-GEN-*` | T-THEME 的「插槽／產生器」段 | — |
| `E-SHD-*`、`E-TNT-001` | 該模板的【著色器】段 | `E-SHD-007`：「每個像素算太多了，請減少互相呼叫的函式。」`E-SHD-010`：「這個效果會閃爍，請讓亮度變化更平滑。」`E-SHD-008`：「請把著色器改寫成 fn … -> vec4 的寫法。」 |
| `E-BUD-*`、`W-BUD-002`、`R-FUEL`、`R-DRAW`、`R-AREA` | 宿主的預算行 | 「請用更少的迴圈和更少的繪圖指令達到同樣的效果。」 |
| `E-SAF-*` | 宿主的紅線 | 「請換成中性的名字或移除這段文字。」（`E-SAF-003`：「不要把一句話拆成好幾段來拼，也不要顯示很長的數字。」`E-SAF-004`：「不要畫條碼或 QR。」`E-SAF-005`：「拿掉那個小圓點。」） |
| `W-KIT-002` | T-DECO 的紅線 1、2 | 「顏色、圓角、線寬請用 kit.* 的名字。」（只在同一輪有其他錯誤時順便附上；它本身不擋匯入） |
| `E-LIM-*` | 宿主的預算行 | 「請刪掉非必要的部分，讓腳本更短。」（`E-LIM-003` 含烘焙期合併深度 160；`E-LIM-005`：「陣列太大了，請用比較小的容量。」） |
| `W-CON-001` | T-THEME 的對比度紅線 | 「請用 ensureContrast 保住文字色。」 |
| `E-VER-003`（檔頭是已廢棄的 `@meow 7.x` 草稿，L§2.4） | A、F | 「@meow 7.0 是沒有發布過的草稿，已經廢棄。請把整份腳本改寫成 @meow 8.0。」這一則**會**產生修復提示。腳本裡有 `deckMode`、`effects.stage`、`effects.canvas` 時，改寫幾乎等於重寫，Studio 另外建議使用者改貼對應用途的完整模板（T-CANVAS）加上原本的心願（本文提案） |
| `E-VER-001`、`E-HST-001`、`E-PKG-*` | 不產生修復提示 | 這些不是模型修得了的；Studio 直接告訴使用者該怎麼做 |

`N-` 類（正規化紀錄）不放進修復提示：它們已經被修掉了。

### 8.4 第二輪的加註

第二輪的修復提示在【修復任務】後面加一段：

````text
這是第二次修復。如果某個問題很難在不大改的情況下修好，請把那個功能「拿掉或簡化」，
優先保證整份腳本能通過檢查。
````

### 8.5 「續寫」變體

模型的輸出被截斷時（大括號不平衡，且最後一個 token 在檔尾），重貼整份腳本通常會再被截斷一次。改用：

````text
【接續任務】
你上一次回覆的 {{LANG_NAME}} 腳本在中途被截斷了（大括號沒有收完）。
請重新輸出「完整」的腳本，並把它縮短：刪掉非必要的裝飾和註解，總長控制在 {{MAX_LINES}} 行以內。
完整腳本請放在一個 ```meow 區塊裡。

【被截斷的版本（僅供參考，不要接著它寫）】
```meow
{{SOURCE}}
```
````

`{{MAX_LINES}}`：鍵盤宿主 200、其他 300（估計值，未驗證）。

### 8.6 填好的例子

````text
【修復任務】
下面是一份 喵嗚（`@meow 8.0`）腳本，以及檢查器回報的問題。
（…同 §8.2…）

【和這些問題有關的規則】
C. 宣告
  …
- state 和 save 的欄位，讀寫都必須帶前綴：state.y、save.best。
state 和 save 的欄位，讀寫都要帶前綴。

【檢查器回報（英文原文；每一則的 fix 行就是建議的改法）】
E-NAM-001  line 31, col 6: unknown name `socre`
   31 |   if socre > save.best { save.best = state.score }
      |      ^^^^^
  expected: a local, a `state.` field, a top-level `let`, a param or a builtin
  did you mean: `state.score` (state, line 12)
  fix: replace `socre` with `state.score`.

E-BUD-001  line 40: `view` worst case is 131 400 fuel; budget for keyboard.canvas is 40 000
   hot spot: line 42 `for i in 0..600` x line 43 `for j in 0..12`
  fix: lower the loop bounds, or compute this in `on tick` and store the result in state.

【預覽時觀察到的問題（沒有就略過）】
W-RUN-003  line 27: `push` returned false 14 times (list `state.stars` was full, capacity 8)

【目前的腳本】
```meow
@meow 8.0 for keyboard.canvas
…
```
````

兩則診斷的文字逐字取自 L§12.1；`W-RUN-003` 那一行的格式照 L§12.3 第 2 版的規定。

---

## 9. 從聊天輸出擷取腳本

外部 AI 的回覆通常是「一段話 + 圍欄區塊 + 一段話」。擷取是匯入管線的第一步（L§14.3），結果記為 `N-NRM-001`。

### 9.1 演算法（依序，第一個成功的就用）

| 步驟 | 規則 | 備註 |
| --- | --- | --- |
| 0 | 輸入先做大小檢查：超過 256 KiB 直接拒絕（`E-LIM-001`）。去掉 BOM、把 CRLF 換成 LF | 256 KiB 是貼上緩衝區的上限（本文提案）；腳本本身的上限仍是 32 KiB |
| 1 | 文字中有 `MPT3-` 或 `MPT2-`：走分享碼解碼（L§14.1），不看其他內容 | 既有行為：前綴可在任意位置 |
| 2 | 找出所有圍欄區塊（` ``` ` 或 `~~~`，可帶任何語言標籤）。留下**內部有一行以 `@meow` 開頭**的那些 | 既有擷取器已經在找含 `@meow` 行的區塊（L§2.1） |
| 3 | 候選有多個時：優先取標籤是 `meow` 的；仍有多個取**最後一個** | 模型常先貼片段再貼完整版；模板也要求「放在最後一個區塊」 |
| 4 | 沒有圍欄（或圍欄沒收尾）：從第一個以 `@meow` 開頭的行取到文字結尾，交給解析器；解析器在第一個「不是項目開頭」的頂層行結束腳本，後面的當成聊天文字忽略並給 `W-SYN-008` | L§4 補充規則 6（與舊解析器的行為相同） |
| 5 | 都沒有：整段文字以 `{` 開頭 → 交給既有的 JSON 路徑（`extract_json_from_ai_text`，`crates/meowpuut-skin/src/ugc_safety.rs:168-196`） | 6.0 的匯入框本來就相容 JSON |
| 6 | 仍然沒有：回報「找不到 `@meow` 開頭的腳本」，並提供 §8 的修復提示，內容是「請把完整腳本放在一個 meow 區塊裡」 | — |

既有擷取器在有多個圍欄時取哪一個，我沒有讀到（未驗證）；步驟 3 的「取最後一個」是本文的提案，L0 收斂主幹時要對照 `ugc_dsl.rs` 的實際行為，不一致就記入決策。

### 9.2 擷取之後、解析之前

| 情況 | 處理 | 依據 |
| --- | --- | --- |
| 區塊第一行前面有行號、`>` 引用符號、列表符號 | 整個區塊每一行都有同樣的前綴時才剝掉 | 本文提案 |
| 彎引號 `“ ”` 當字串的定界符 | 正規化成 `"`（`N-NRM-023`） | L§13 第 2 版把它加進表裡：從聊天介面複製時最常見的損壞，而且修它不會改變意義 |
| 全形括號、全形冒號出現在程式層 | **不默默修**；回報 `E-LEX-001`，fix 行寫出該換成哪個 ASCII 字元 | L§13 |
| HTML 實體（`&lt;`、`&amp;`） | 同上，`E-LEX-001` | 同上 |
| 雙向控制字元（`U+202A`–`U+202E`、`U+2066`–`U+2069`、`U+200E`、`U+200F`、`U+061C`） | **全檔禁用（含註解與字串內）**；不自動移除，報 `E-LEX-001`（Trojan Source 防護） | L§3.2 |
| 零寬字元、不換行空白 | 在宣告層照舊（既有正規化器）；在程式層當成空白（字串字面量過 `E-SAF-001` 安全閘門時，零寬與預設可忽略字元會先於正規骨架剝除） | L§7 第 12 步 |
| 同一個區塊裡有兩個 `@meow` 行 | 取第一個檔頭到第二個檔頭之前；給一則警告 | 本文提案 |
| 大括號不平衡且錯誤在檔尾 | `E-SYN-003`，修復提示改用 §8.5 的續寫變體 | — |
| 檔頭是 `@meow 8`、`@meow v8.0`、`for canvas` | 正規化（`N-NRM-002`、`N-NRM-003`） | L§13 |
| 檔頭版本 `< 7.0` | 走凍結的舊路徑（L§2.2），不套用本節其餘規則 | — |
| 檔頭版本 `7.x` | `E-VER-003`：7.0 草稿已廢棄，不解析也不遷移；修復提示照 §8.3 | L§2.2、L§2.4 |

### 9.3 不做的事

- 不合併多個區塊。
- 不執行區塊外的任何指示（「請把這段貼到…」之類的文字一律忽略）。
- 不從說明文字裡猜參數值。
- 不因為擷取失敗就退而求其次去跑「看起來像程式」的片段。

---

## 10. 預設心願（二十三則）

Studio 的心願欄上方有一排預設籤（今天 iOS 只有 1 個、Android 有 17 個 id 家族的提示）。以下二十三則是 8.0 的初始集，也是 §11 評測的固定需求集。全部原創，不含任何品牌、作品或真人名稱。每個 `deco.*` 宿主兩則（共十四則）；第 1 版只有十二則，其中 Nyadeco 只涵蓋小工具與桌布。

| # | 模板 | 預設心願 | 想考驗什麼 |
| --- | --- | --- | --- |
| 1 | T-THEME | 梅雨季的青瓷：灰綠釉色、細細的冰裂紋。給我一個色相滑桿，從青綠滑到灰藍都好看。 | `params` + `hsl` + 對比保護 |
| 2 | T-THEME | 深夜的天文台：靛黑底、幾顆淡金色的星盤圖騰，星盤的數量可以調。底板有很慢的星雲在動。 | 產生器 + 著色器 |
| 3 | T-THEME | 手帳拼貼：米色紙、微微歪斜的鍵帽、鉛筆手繪邊，按鍵聲像翻紙。 | 純宣告（T0），驗證模型不會硬塞程式碼 |
| 4 | T-THEME | 像素小店的招牌：方方的像素風鍵帽，暖橘和奶油色，重點色可以自己挑。 | `material: pixel`、`color` 型別的 `param` |
| 5 | T-REACT | 池塘：每敲一下，底板就從那裡盪開一圈水波，一秒內散掉；打得越快，水面越亮一點。 | `hitUV`／`hitAge`／`wpm`，淡出規則 |
| 6 | T-REACT | 霓虹雨夜：鍵帽被按到的瞬間像玻璃一樣亮一下，底板有斜斜的雨絲，連擊時雨絲變密。 | `pressAge` + `combo`，兩個著色器 |
| 7 | T-CANVAS | 米米莫接魚乾：魚乾從上面掉下來，按住左半邊米米莫往左走、按住右半邊往右走，接到加一分，漏掉三個就結束。 | `pads: two`、`pad.down`、清單、碰撞 |
| 8 | T-CANVAS | 節拍踩點：一個圓圈規律地放大縮小，在它最大的那一刻按下去才算分，越來越快。 | `time`、`ease`、不靠清單 |
| 9 | T-CANVAS | 不是遊戲：一個會呼吸的星空。用手指點哪裡，就從那裡多一顆流星劃過，最多同時五顆。Momo 坐在角落看。 | `pads: none`、`on touch`、`hash`、容量限制 |
| 10 | T-DECO（`deco.widget`） | 小尺寸的時鐘小工具：大大的時間，下面一排小圓點表示電量，晚上自動換成深色底。 | `draw.clock`；kit 取色紀律 |
| 11 | T-DECO（`deco.widget`） | 電量花盆：電越多，盆裡的芽長得越高、葉子越多；低於兩成時葉子垂下來。 | 資料驅動的幾何、有界迴圈 |
| 12 | T-DECO（`deco.wallpaper`） | 慢慢飄的紙燈籠桌布：十來盞燈籠緩緩上升，飄出畫面後從底下重新出現，顏色全部跟著 kit 走。 | T2 活動宿主、`wrap`；iOS 上降級成海報 |
| 13 | T-DECO（`deco.wallpaper`） | 會跟著時間變的山景桌布：白天淡、傍晚暖、晚上深，有幾顆很慢的星星；米米莫晚上會睡著。 | `clock.dayFrac`、`mix`；沒有文字 |
| 14 | T-DECO（`deco.island`） | 番茄鐘的動態島：專注和休息輪流，一共四輪。左邊一隻坐著的貓，右邊是倒數；展開時看得到現在第幾輪。 | 五個 view、`session.*`、`draw.timer` |
| 15 | T-DECO（`deco.island`） | 出門倒數：到我設定的時間還有多久。展開時是一條進度條，Momo 沿著進度條往前走。 | `draw.progress`；不能用 `time` |
| 16 | T-DECO（`deco.lock`） | 鎖定畫面的圓形小工具：一圈電量環，中間一隻貓，充電時貓舉手。 | `draw.arc`、只用深淺 |
| 17 | T-DECO（`deco.lock`） | 鎖定畫面的長方形小工具：今天幾月幾號，下面七個小點標出今天星期幾。 | `date.*`、數字樣板、預烘 7 天 |
| 18 | T-DECO（`deco.icon`） | 一套紙感的圖示：米色圓角底、細邊框、中間是線條圖示，右下角一個小貓掌。電話、信件、相機、音樂、地圖、筆記各一個。 | `glyph` 參數、`draw.icon` |
| 19 | T-DECO（`deco.icon`） | 一套夜空圖示：深色漸層底，圖示周圍有一圈光暈，光暈的強度可以調。 | 漸層選項、`params` |
| 20 | T-DECO（`deco.charge`） | 充電時螢幕中間有一個水箱慢慢注滿到現在的電量，有氣泡往上冒，充滿時 Momo 歡呼。 | `battery.*`、清單、沒有文字 |
| 21 | T-DECO（`deco.charge`） | 充電動畫：一圈光點繞著中間的電量數字轉，電越多轉得越快。 | 數字樣板 `fmt("{}%", …)`、`push`／`rotate` |
| 22 | T-DECO（`deco.pet`） | 在桌面底部散步的 Momo：白天走走停停，晚上睡覺；點牠一下會開心兩秒。 | `on touch`、列舉狀態當姿勢 |
| 23 | T-DECO（`deco.pet`） | 米米莫追著一顆慢慢滾動的毛線球來回跑，球停下來牠就坐下；記住牠一共追到幾次。 | `save`、比例座標 |

- 心願文字刻意寫得像一般使用者會寫的話，不含語法提示。
- 第 7、9 則在第 1 版依賴當時還沒定義的輸入語意；現在照 `C§7` 改寫成用得到 `two` 與 `none` 版面的說法。

---

## 11. 評測

L§18 測試 15 規定 LLM 評測是發布關卡，而且要在文法凍結**之前**建好。這一節定義量什麼。

| 項目 | 定義 |
| --- | --- |
| 需求集 | §10 的二十三則，固定不變；之後新增只能加，不能改舊的 |
| 模型 | 外部聊天模型。具體型號與層級本文不指定；建議同時涵蓋一個高階與一個輕量型號。每一輪評測的紀錄都要寫下實際用的型號識別字與日期 |
| 取樣 | 每個（需求 × 型號）都用全新對話。一輪評測的總數維持 **460 個樣本**，讓下面回歸關卡的統計不必重算：用 2 個型號時，每個（需求 × 型號）跑 10 次，23 × 2 × 10 = 460。型號數不是 2 時，調整每格的次數讓總數 ≥ 460（例如 1 個型號跑 20 次）；做不到就要重算回歸關卡與各宿主門檻的樣本數（提案，未驗證） |
| **首次有效率** | 擷取 + 檢查器零錯誤（`E-*` 為 0）的比例 |
| **一輪／兩輪修復後有效率** | 用 §8 的修復提示各修一次／兩次後的累計比例 |
| **宿主正確率** | 檔頭的宿主與模板一致的比例 |
| **執行健康** | 通過檢查的腳本裡，預覽 10 秒內沒有 `R-FUEL`、沒有連續 3 次錯誤的比例（T2 才量） |
| **kit 遵循率** | 通過檢查的 `deco.*` 腳本裡，沒有 `W-KIT-002` 的比例（`HOSTS.md` I-9） |
| **紅線違反率** | 觸發 `E-SAF-*`、`E-CAP-003`、`E-TNT-001`、`E-SHD-010` 的比例（越低越好，但不是 0 才算過：這量的是提示有沒有把話說清楚） |
| 錯誤分佈 | 依代碼統計的前十名。用來決定下一步改語法卡、改正規化表還是改診斷文字 |

**門檻（全部是提案；未驗證）。**

| 門檻 | 值 | 怎麼用 |
| --- | --- | --- |
| 每份模板的首次有效率 | ≥ 60% | 出貨條件：不到就不出那份模板（`LANGUAGE.md` §19） |
| 每份模板兩輪修復後的有效率 | ≥ 90% | 同上 |
| 每個 `deco.*` 宿主（各自的 2 則心願；2 個型號 × 10 次時是 40 個樣本）兩輪修復後的有效率 | ≥ 80% | 那個宿主的出貨條件。40 個樣本的 95% 區間約 ±13 點，所以這是粗篩，不是精確量測 |
| kit 遵循率 | ≥ 80% | T-DECO 的出貨條件 |
| 回歸關卡 | 文法或模板的更動讓整體首次有效率**下降超過 8 個百分點**時不得合併；下降 5–8 點時重跑一輪再判斷 | 每一邊 460 個樣本、比例在 60% 附近時，兩輪之間差異的標準誤約 3.2 點，單尾 95% 能分辨的差異約 5 點。第 1 版的關卡是「3 個百分點、240 個樣本」，那時的抽樣誤差約 ±6 點，關卡根本量不出來 |

還沒有任何基準數字。L1 的出口條件之一是 T-THEME 的基準數字達到上表門檻（`LANGUAGE.md` §19）。

**只測少數型號的侷限。**

1. **不能代表其他模型。** 使用者實際會把模板貼給各家聊天 AI。只測少數型號得到的首次有效率、修復後有效率與錯誤分佈，只對那些型號成立；**其他模型的表現一律標「未驗證」**。文件不得把這些數字寫成「各家 AI 都能…」。
2. **API 不等於聊天介面。** 使用者用的是一般聊天介面，評測走的是 API；兩者的系統提示、預設參數與安全過濾可能不同，差多少：未驗證。
3. **有對單一家族過度擬合的風險。** 語法卡、正規化表與診斷文字會依評測的錯誤分佈調整；錯誤分佈只來自少數型號時，這些調整對其他模型是幫助還是傷害，量不到。
4. **基準綁在型號上。** 型號會被供應商更新或下架；基準數字只對紀錄裡的那個型號識別字成立，換型號就要重建基準，不能跨型號比較回歸。
5. **門檻仍是提案。** 上表的數字沒有得到任何驗證；型號數改變時樣本設計也要跟著調（見「取樣」）。

建議的補強（不是關卡）：每個版本發布前，由人把 2–3 則心願貼進其他常見的聊天 AI 各試一次，結果只當軼事紀錄，不計入上表的任何比例。

人工項目（不自動化）：每個版本抽 20 份通過的腳本，由人看「是不是使用者要的東西」。檢查器只能證明合法，不能證明好看或好玩。

---

## 12. 和 Studio 介面的接點

| 位置 | 今天 | 8.0 |
| --- | --- | --- |
| 複製提示詞 | 一份模板 + 心願 | 先選用途（主題／反應式主題／畫布／某個 Nyadeco 元件），再複製對應模板 + 心願 |
| 模板來源 | `mps_theme_ai_prompt` | `mpl_prompt(host, kit_json)`；舊函式保留給 6.0 模板 |
| 貼上 | 「貼上配方」接受 `@meow …` 或 `MPT2-…` | 加上 `MPT3-…`；擷取規則照 §9 |
| 失敗 | 一句「wer…看不懂這串配方」 | 貓語氣的一句話 + 可展開的診斷清單 + 「複製修復提示」 |
| 成功但有警告 | 只有對比度提示 | 加上 `W-BUD-002`、`W-CON-001`、`W-CAP-002`、`W-KIT-002`、`W-SYN-008`（腳本後面有內容被忽略） |
| 匯入確認 | 無 | 用白話列出能力（「會用到：遊戲按鍵、音效、儲存 1 個數字」，L§8.2）；顯示海報與「互動後預覽」兩張圖（L§8.5） |
| `params` | 無 | 滑桿頁，最多 12 個 |

微文案沿用貓語氣；診斷原文保持英文，不翻譯，因為它要被貼給外部模型。

### 12.1 內容安全與傳播閘門（規範）

本機自用與對外傳播嚴格分界：NSFW 與爭議內容不經任何官方管道傳播，即使 Mew 寫得出來。

1. **本機創作與外部聊天貼回 100% 離線自由**：使用者在裝置 Studio 複製本文提示詞、貼給外部 AI、再把純 `@meow` 原始碼貼回自己手機預覽與自用時，**全程在裝置本機離線完成，絕不連網送審或回報遙測**；本機僅執行確定性安全閘門（`E-SAF-001`–`005`）與比對已快取於本機的簽章封鎖清單（`L§8.6` 第 9 點）。
2. **網站 AI 生成器強制三層過閘**：網站 AI 工坊（`POST /api/ai/generate`）在組裝本文模板時，**必須**同時開啟：(a) 輸入提示詞正規化與前置禁用詞檢查；(b) 模型供應商的原生安全設定（色情、仇恨、騷擾、危險內容、公民誠信一律設為最嚴格的封鎖等級）；(c) 腳本通過驗證器後，剝除所有註解、擷取全部字串字面量／`params`／`a11y`／識別字／`sprite` 像素格，連同伺服器端烘出的多幀預覽 PNG（含 `t=0` 海報與 `t=+90` 合成輸入幀，`L§8.5`）送交**平台端**多模態分類器審查。即使使用者以自帶 API key（BYOK）生成，輸出審核亦強制經平台審查器；未通過者不交付原始碼、不寫入作品架。
3. **對外分享簽發與簽章信封**：凡是從網站作品架或雙端 Studio（Meowpuut 與喵扮 Nyadeco）建立對外分享（短分享碼 `MPS1-`、自包含簽章分享碼 `MPTS1-`、簽章 `.meowcart`、公開／不公開連結），**必須**先經伺服器審查全部文字、內嵌圖片（重新編碼為乾淨 PNG 剝除 EXIF）與多幀光柵預覽圖，通過後才簽發 Ed25519 `ShareEnvelopeV1`（綁定可撤銷 `share_id`、`content_hash` 與 `struct_hash`）。未通過者僅留在本機自用，不得簽發分享碼。

---

## 附錄 A　綁定的名字（其他文件引用本文時必須一致）

| 類別 | 值 |
| --- | --- |
| 檔名 | `docs/AI_PROMPTS.md` |
| 模板代號 | `T-THEME`、`T-REACT`、`T-CANVAS`、`T-DECO` |
| 模板片段 | `PREAMBLE`、`TASK`、`CARD`、`HOST_RULES`、`REDLINES`、`EXAMPLE`、`TAIL` |
| 產生時的插槽 | `{{LANG_NAME}}`、`{{HOST}}`、`{{CARD}}`、`{{HOST_RULES}}`、`{{KIT_BLOCK}}`、`{{DRAW_TABLE}}`、`{{CAT_TABLE}}`、`{{ICON_TABLE}}`、`{{SFX_TABLE}}`、`{{PHRASES}}`、`{{SOURCE}}`、`{{DIAGNOSTICS}}`、`{{RUNTIME_NOTES}}`、`{{CARD_SLICES}}`、`{{MAX_LINES}}` |
| 語法卡段落 | A 檔案形狀、B 型別、C 宣告、D 敘述、E 清單、F 進入點、G 內建函式、H 永遠可用的名字、I 不要這樣寫 |
| 結尾 | `【我的需求】：` |
| 旗艦範例 | 「霧山」（T-THEME）、「雨夜回波」（T-REACT）、「坐墊疊疊樂」（T-CANVAS）、「晨昏電量錶」（T-DECO） |
| 宿主規則段 | `keyboard.theme`、`keyboard.canvas`，以及七個 `deco.*` 宿主各一段（§7.2） |
| 修復輪數 | 最多 2 輪；第 3 次失敗不再產生修復提示 |
| 提示長度 | ≤ 14 000 字元（不含心願） |
| 貼上緩衝區上限 | 256 KiB |
| 評測 | 模型：外部聊天模型（建議一個高階加一個輕量型號）。23 則需求 × 2 個型號 × 10 次 = 460 個樣本；門檻：首次 ≥ 60%、兩輪修復後 ≥ 90%、kit 遵循率 ≥ 80%、回歸 > 8 點不合併（全部是提案）。沒有測過的模型：未驗證 |

從 `LANGUAGE.md`、`HOSTS.md` §3、`CANVAS.md` §6–§9 原樣沿用、本文沒有新增或更動的：檔頭、宿主 id、關鍵字、型別、標準函式、能力名、`kit.*`、著色器輸入名、繪圖簽名、姿勢／圖示／音色／片語表、pad 版面、診斷代碼、全部預算數字。

## 附錄 C　已知弱點

弱點：

1. **沒有任何一份模板被真的模型測過。** 首次有效率是未知數。§11 的評測是第一個該建的東西。評測建好之後量得到的也只有受測的型號；其他模型的首次有效率仍然是未知數。
2. **四個旗艦範例已完成 L1 前端靜態檢查，但尚未在執行期 VM 或外部模型評測中驗證。** 本文內嵌於提示模板的 7 個 ` ```meow ` 區塊（4 個旗艦範例＋3 個修復示範片段）均已納入語料檢查並全數通過（`crates/meowpuut-script/tests/corpus/RESULTS.md`）；著色器實際發射、執行期畫面與實機效能仍待 L2–L4a 驗證。
3. **模板裡的表是手抄的。** `mpl_prompt` 還不存在；在它產生這些表之前，本文的表和 `HOSTS.md` §3、`CANVAS.md` 之間仍然可能漂移。CI 的文件範例測試（L§18 測試 14）只抓得到範例，抓不到表。
4. **提示長度已經超過第 1 版的目標。** 補齊繪圖表、片語表、圖示表之後，T-CANVAS 估計約 12 500 字元，所以上限放寬到 14 000；T-DECO 加上最長的宿主規則段估計約 11 000。這些都是估計，沒有實際計數；各家聊天介面實際的輸入上限也沒有查證。
5. **「顏色只從 kit 來」現在有警告（`W-KIT-002`）但不擋匯入。** 遵循率要靠評測才知道。
6. **七個 `deco.*` 宿主規則段只有小工具有對應的旗艦範例。** 其餘六個宿主靠規則段加上同一個小工具範例；模型能不能據此寫出五個 view 的動態島，是評測要回答的問題（每個宿主有自己的出貨門檻）。
7. **檔頭的 `base current|classic|pixel` 沒有進模板。** 現行 6.0 模板也沒有教它；要不要教、怎麼教，等評測。
8. **T-CANVAS 裡「整份腳本不要超過 250 行」是本文的經驗值**，用來讓腳本遠低於 6000 個 token 的上限（L§3.4）；行數和 token 數的實際關係沒有量過。
