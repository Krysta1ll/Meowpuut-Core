// Generated from Engine/docs/mew/AI_PROMPTS.md (§3 CARD + §4 T-THEME) for mps_theme_ai_prompt.
// Keeps legacy meowpuut_skin::ugc_safety::AI_THEME_PROMPT_TEMPLATE intact for legacy 6.0 tests.

pub(crate) const MEW_8_THEME_PROMPT_TEMPLATE: &str = r##"【關於喵撲輸入法（Meowpuut）】
喵撲輸入法是一款跨平台的離線中英日輸入法，候選列上住著兩隻小貓（米米莫與 Momo），打字內容全程不離開裝置。
它的「主題工坊」用一種叫 喵嗚（Mew） 的小語言描述主題：寫好的腳本貼進去，就會變成一套鍵盤外觀。

【你的任務】
請擔任喵撲的材質與互動設計師，依照最下面的風格需求，寫出「一份」合法的 `@meow 8.0` 鍵盤主題腳本。
你可以先用兩三句話說明構想；腳本必須完整放在最後一個 ```meow 區塊裡，區塊後面不要再寫東西。

【喵嗚（Mew） `@meow 8.0` 語法卡】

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

【這個宿主給你的東西：keyboard.theme】
- 第一行寫：`@meow 8.0 for keyboard.theme`
- 這是「烘一次＋向量視圖＋動態著色器」的完整主題：
  - `params / let / ${...}` 插槽在安裝或拉動滑桿時求值，沒有 `state / save / on / rand`。
  - **真正讓你做出獨一無二外觀的三大武器**（千萬不要只改色相、套舊印章）：
    1. **`view backdrop { ... }`、`view overlay { ... }`、`view keycap { ... }`（自由向量與像素精靈繪圖！）**
       - `view backdrop` 畫在鍵盤底板與按鍵後方，最適合親手繪製題材專屬風景、雪景松枝、花環、建築剪影、幾何窗格、星塵光斑。
       - `view overlay` 畫在按鍵上方，可畫細緻邊角金線框、角落裝飾物、前景微光；預設在小貓上方，可在 `surface` 寫 `overlayLayer: belowPopup` 放到氣泡下方，或寫 `deckShaderLayer: overBackdrop` 讓底板著色器疊在 `backdrop` 上。
       - `view keycap` 會對每顆按鍵各跑一次（以 `thisKey.x / y / w / h / row / col / role / index / count / dimmed` 讀取目前鍵位座標，在每顆鍵左上角 `(0, 0)` 到 `(thisKey.w, thisKey.h)` 座標內畫微縮邊角飾線或印記；單鍵請克制在 8 個指令內）。
       - **注意**：`keyboard.theme` 的 `view` 裡**沒有 `time`、沒有 `rand`、不能用 `${}`**，只寫純幾何畫圖（用 `box.w`、`box.h`、`kit.*`、`device.scheme`、`params`、`let`、`hash(i)`、`for`、`if`、`draw.*`）。
       - **常用 `draw.*` 簽名**（顏色支援 `#RGB/#RRGGBB/#RRGGBBAA`、`alpha(c, a)`、`mix(a, b, t)`、`scheme(#亮, #暗)`）：
         `draw.rect(x, y, w, h, c, {outline: w}?)`   `draw.rrect(x, y, w, h, r, c, {outline: w}?)`
         `draw.circle(cx, cy, r, c, {outline: w}?)`  `draw.ellipse(cx, cy, rx, ry, c, {outline: w}?)`
         `draw.tri(x0, y0, x1, y1, x2, y2, c, {outline: w}?)`  `draw.poly([vec2(x, y), ...], c, {outline: w}?)`
         `draw.line(x0, y0, x1, y1, c, {width: w}?)`   `draw.arc(cx, cy, r, 0deg, 180deg, c, {width: w}?)`
         `draw.bezier(p0, c1, p1, c, {width: w}?)`     `draw.linearGrad(x, y, w, h, c0, c1, {angle: a}?)`
         `draw.radialGrad(cx, cy, rx, ry, c0, c1)`     `draw.sprite(mySprite, cx, cy, {scale: s, rot: a, flipX: true}?)`
         `draw.cat("mimimo"|"momo", "sit"|"peek"|"cheer"|"sleep"|"loaf", cx, cy, size, {rot: a, flipX: true}?)`
         `draw.icon("star"|"heart"|"paw"|"moon"|"sun"|"leaf"|"cloud"|"drop"|"music"|"bolt", cx, cy, size, c)`
         `draw.path(c, {width: w, fill: "nonzero"|"evenodd", cap: "round", join: "round"}?) { path.move(x, y)  path.line(x, y)  path.quad(cx, cy, x, y)  path.cubic(c1x, c1y, c2x, c2y, x, y)  path.close() }`
         座標變換與環境動效必須成對：`draw.push()` → `draw.translate(dx, dy)` / `draw.rotate(deg)` / `draw.scale(sx, sy)` / `draw.alpha(a)` / `draw.ambient("pendulum"|"breathe"|"drift"|"pulse"|"spin", {speed: 0.4, amp: 3.5}?)` → 圖形 → `draw.pop()`。
       - **`sprite` 像素貼圖**（放在 `declarations` 之前）：
         `sprite holly { palette { R: #C83E37  G: #2D6A4F }  rows { "..G.." ".GRG." "..G.." } }`
       - **注意頂欄小貓避讓**：候補列兩側（左側或右側依使用者設定而定）可能坐著 `effects { cats: perched }` 小貓，`view overlay` 的頂部吊飾請置於最外側邊角或預留安全距，避免和頂欄小貓撞車。
    2. **多區色彩層次與逐鍵跳色（`override`）**：
       - 在 `keycap` 內用 `override <target> { fill #L -> #L2 text #T border #B glow #G r 10 }`（支援 `return|space|shift|delete|symbols|toggleLang|comma|period|row0~row3|a~z|0~9|r0c0~r3c9`）單獨點亮確認鍵、空白鍵、Shift 或特定字鍵。注意 `override` 目前為靜態單色（寫明確 hex）；對比度也需清清楚楚。
    3. **真數學 SDF／粒子散景著色器（`deckShader` / `capShader`）**：
       - 善用 `fract`、`floor`、`length`、`smoothstep`、`atan2` 與偽隨機哈希公式 `fract(sin(dot(cell, vec2(12.9898, 78.233))) * 43758.5453)` 在著色器裡做出星塵、雪花、折射波紋、拉絲織紋或幾何光暈，取代千篇一律的 `sin/cos` 條紋。
- 插槽規則：只有在宣告區塊（`surface / palette / keycap / layers / motifs / rigs`）裡才寫 `${運算式}`，單位寫在括號外面（如 `at ${x}% ${y}% scale ${s}x`）。位置與比例的插槽後面一定要帶單位 `%` 或 `x`。
- 產生器：只有在 `layers / motifs / rigs` 區塊裡可寫 `for i in 0..n { ... }` / `if ... { ... }`（展開上限：motifs 8、layers 16、rigs 12）。在 `view` 裡可直接寫多行 `for` / `if` 與區域 `let / var`。
- 必備區塊：至少寫齊 `palette light` 與 `palette dark`，並補齊 `surface / keycap / effects / layout / type`。

【高審美設計鐵律（避免千篇一律像粗糙換色）】
1. **禁止硬套無關的 `motifs` 舊印章**：`motifs` 只有 16 個固定圖案（山脈、拱門、太陽紋、鳥居、蓮花等）。只要使用者要求的題材不是那 16 種之一（例如聖誕、萬聖、霓虹、甜點、蒸汽龐克、花藝、油畫、星夜等），**一律不要用 `archway` / `sunburst` 硬湊！請改用 `view backdrop`、`view overlay` 與 `sprite` 親手畫出真正的題材物件與場景構圖**（例：聖誕畫層疊松針樹冠、金色星芒、拐杖糖紋與雪花；科幻畫精密 HUD 刻度環與全像稜線）。
2. **拒絕萬年灰米色單一公式**：嚴禁套用「底板和鍵帽都用同一個 `hsl(hue, 0.28, 0.92)` 淡米灰、深色膠囊配淡字」的模板！必須主動拉開背景（`deck`）、一般字母鍵（`keys`）、功能鍵（`util`）與重點強調鍵（`override return / space / shift`）之間的色相、明度與飽和度對比，做出鮮明、乾淨、不混濁的主題色彩結構。
3. **鍵帽造型克制俐落**：日常文字鍵盤（含 41 鍵注音）空間緊湊，預設優先使用 `squircle`、`rounded`、`cushion` 或 `chamfer`，邊框優先 `none`、`glow` 或 `stitched`，配合恰當圓角（`r 7~11`）與輕盈陰影；**除非主題明確需要復古打字機圓鍵或機械圓環，否則不要隨便用 `circle + rim double` 擠爆鍵盤！**
4. **亮暗雙色獨立精調**：`palette light` 與 `palette dark` 要分別構思有呼吸感的明暗氛圍，且四組文字對比（`ink/barBg`、`keyText/keyChar`、`keyText/keyUtility`、`pillText/pill[0]`）必須 ≥ 4.5:1（可用 `ensureContrast(fg, bg, 4.5)` 保底）。

【宣告區塊完整語法】
- 零字零圖規則：不含名稱、作者、外部圖片/音效或單鍵字面文字；`marks` 只能 0~6 個純標點。
- `surface`：
  `material: (glass|frosted|matte|enamel|pixel|metal|acrylic|leather|paper|holographic) 0~150%`
  `glass: (capsule|wave|cloud) (soft|balanced|vivid)`
  `barStyle: capsule|platen|lcd|scroll|liquidIsland`
  `deckShaderLayer: underBackdrop|overBackdrop`   `overlayLayer: abovePopup|belowPopup`
  `shader: (none|liquidGlass|waterRipple|inkDiffusion|filmRelief|iridescentSilk) (0~1.5)x speed (0.1~0.2)x scale (0.4~2.5)x [#L [/ #D]]`（閃爍檢查：內建光效一律寫 speed；強度 1.25x 以下 speed 最多 0.2x，更高時最多 0.18x；省略 speed 等於 1x，會被 E-FLK-002 拒絕）
  `circadian: on warmth (0~100)% [dawn #HEX] [noon #HEX] [dusk #HEX] [night #HEX]`
- `keycap`：
  `style: shape (rounded|pill|squircle|bevel|flat|circle|chamfer) rim (none|chrome|double|glow|stitched) profile (flat|concave|convex|pillow) r 0~16 opacity 25~100% shadow 0~100% border 0~2pt press (tint|scale|glow|stepped)`
  `sculpt: depth 0~8pt skirt #L [/ #D] light 0~360deg legend (flat|debossed|embossed|glowing) ornament (none|catEars|cornerRivets|scallop|gemFacet) subsurface 0~100%`
  `spatial: gradient <horizontal|vertical|radial|diagonal> [#A, #B, ...] [/ [#D1, #D2, ...]] [強度%] zone <checkerboard|vowels|splitHands> #fill [/ #dark] jitter <deg>deg r <pt>pt hand <pencilDouble|inkBleed|stitchStamp>`
  `artisan (space|return|shift|delete) { motif <kind> accent #L [/ #D] resin <0~100%> }`
  `override <target> { fill #HEX [-> #HEX2] text #HEX border #HEX glow #HEX r 0~16 }`
- `motifs`（僅在題材完全吻合時選用，否則留空或用 `view backdrop` 畫）：`mountainRange|moonPhase|waveCrest|sunburst|compassRose|archway|honeycomb|circuitTrace|pawSeal|toriiGate|enamelCrest|lotusPetal|constellationMap|musicStaff|waxSeal|bambooLeaf`
  格式：`<kind> at X% Y% scale Sx rot Ddeg #L [/ #D] @ OP%`
- `rigs`（機械／儀表動態機關，最多 12 個）：
  `(tapeReel|gaugeDial|eqBars|pendulum|searchlight|turntable|piston|orbitRing) bind (tapCount|wpm|lastKeyXY|combo|tapPulse|time) at X% Y% scale Sx gain Gx #L [/ #D] @ OP%`
- `effects`：
  `popups: on|off`   `cats: perched|edges|hidden`
  `scene: (none|typewriterRig|clockwork|inkWash|waterPond|constellation|snowfall) Ix react Rx [#L [/ #D]]`
  `press: (none|ripple|neonBurst|confetti|spotlight|keyBounce) #L [/ #D] Ix MSms`
  `keyLight: (none|waveCross|radialWave|heatmap|barStrike) #L [/ #D] Ix MSms`
  `triggers: return (none|carriageSweep|burst|flash) space (none|wideRipple|energyBar)`
  `particles: (none|petal|sparkle|snow|heart|star) Dx [#L] / [#D]`
  `kinematics: stiffness (80~600) damping (0.25~1.2) sink (0.5~6)pt ripple (0~100)% tilt (0~8)deg`
  `sound: (none|typewriter|mechanical|wood|glass|bubble|retro8bit) pitch (0.7~1.4)x vol (20~100)% bell (off|ding|chime) [scale (off|pentatonic|major|musicBox|kalimba|guzheng|hangDrum)] [attack (none|crispClick|softTick|brassHammer|waterDrop|pluck)] [body (none|woodCavity|porcelain|brassPlate|crystalBowl|hollowBox)]`
- `layout` / `type`：
  `metrics: height (-8~+12)pt gap (2~10)pt / (4~14)pt margin (0~16)pt bottom (0~36)pt`
  `row: symbols toggleLang comma space period return`（可寫 4~7 鍵，必含 `symbols toggleLang space return`）
  `marks: ， 。 ？ ！ 、`
  `font: (system|rounded|serif|mono|pixel) (light|regular|medium|semibold) (auto|alwaysUpper|alwaysLower) scale K% / U% / C%`

【著色器（寫實微光，不遮鍵字）】
- 寫在頂層 `fn`，回傳 `vec4(r, g, b, alpha)`，用 `deckShader @ 35% { use 函式名 }` / `capShader @ 30% { use 函式名 }` 綁定。
- 可選參數名：
  `deckShader`: `uv: vec2   time: num   accent: vec3`
  `capShader` : `keyUV: vec2   deckUV: vec2   time: num   isUtil: num   keyColor: vec3   accent: vec3`
- **注意**：著色器裡不能用 `kit.*`、`scheme`、`noise`、`noise2`、`ensureContrast`、`fmt`；單一著色器最多 2 個常數上界 `for`。頂層 `let` 不要取名 `uv / time / accent`。
- alpha 建議 ≤ 0.50、不得閃爍（每秒明暗切換 ≤ 3 次）。

【紅線】
1. `keyboard.theme` 沒有 `state / save / on / time.* / rand.*`；不要在 `view` 裡讀 `time` 或寫 `${...}`。
2. 不可包含任何品牌名、作品名、網址、人名、單鍵標籤文字，或違反安全規範的內容。

【示範作品（星穹秘鑰 · Bespoke Backdrop + Per-Key Jump + SDF Bokeh）】
請觀察此範例如何**不依賴固定 motifs 印章**，而是用明確主副色層次 + `view backdrop / overlay / keycap` 自繪幾何 + `override` 跳色 + 偽隨機星芒著色器：
```meow
@meow 8.0 for keyboard.theme

params {
  glowStrength: num = 0.75 in 0.2..1.0
  starDensity: num = 10 in 6..14 step 1
}

let nightDeckTop = #101A2C
let nightDeckBot = #090F1B
let giltGold = #DFB86B
let warmIvory = #FAF4E6

surface {
  material: frosted 86%
  glass: capsule balanced
  barStyle: liquidIsland
  deckShaderLayer: overBackdrop
  overlayLayer: belowPopup
}

palette light {
  deck: #EDE7DC -> #DDD3C2 @ 165deg
  bar: #F7F2E8 ink #1E2530 / #5D6674
  pill: #233B63 -> #182949 text #FDFBF5
  keys: #FFFFFF util #DFD6C5 text #1C232D border #C8BCA8 accent #C48B2C
}

palette dark {
  deck: ${nightDeckTop} -> ${nightDeckBot} @ 165deg
  bar: #162338 ink #F5EFE2 / #9AB0CA
  pill: #D6A84E -> #B8872E text #16120B
  keys: #1C2D46 util #132033 text ${warmIvory} border #344B6E accent ${giltGold}
}

keycap {
  style: shape squircle rim glow profile convex r 9 opacity 94% shadow 42% border 0.6pt press scale
  sculpt: depth 2.6pt skirt #CFC4B1 / #0D1727 light 315deg legend debossed ornament cornerRivets subsurface 35%
  override return { fill #B93B2C -> #92281D text #FFFDF8 border #DFB86B glow #E56A54 }
  override space { fill #223B61 border #C89B44 glow #7BA2DA }
}

fn bokehStars(uv: vec2, time: num, accent: vec3) -> vec4 {
  let grid = uv * vec2(12.0, 8.0)
  let cell = floor(grid)
  let local = fract(grid) - vec2(0.5, 0.5)
  let rnd = fract(sin(dot(cell, vec2(127.1, 311.7))) * 43758.5453)
  let tw = 0.45 + 0.55 * sin(time * 1.1 + rnd * 6.283)
  let spark = (1.0 - smoothstep(0.05, 0.36, length(local))) * smoothstep(0.76, 0.96, rnd) * tw * glowStrength
  let haze = exp(-length(uv - vec2(0.5, 0.28)) * 2.4) * 0.22
  return vec4(mix(accent, vec3(1.0, 0.96, 0.86), spark * 0.8 + haze), min(0.48, spark * 0.55 + haze))
}

deckShader @ 36% { use bokehStars }

view backdrop {
  let haloCol = scheme(alpha(#C48B2C, 0.14), alpha(#DFB86B, 0.16))
  let ringCol = scheme(alpha(#233B63, 0.16), alpha(#9DC2F0, 0.22))
  let cx = box.w * 0.5
  let cy = box.h * 0.52
  draw.radialGrad(cx, cy, box.w * 0.45, box.h * 0.48, haloCol, alpha(haloCol, 0.0))
  draw.circle(cx, cy, min(box.w, box.h) * 0.38, ringCol, {outline: 1.1})
  draw.arc(cx, cy, min(box.w, box.h) * 0.31, -35deg, 215deg, ringCol, {width: 0.8})
  for i in 0..starDensity {
    let rx = hash(i * 13 + 7)
    let ry = hash(i * 29 + 3)
    let sx = box.w * (0.08 + 0.84 * rx)
    let sy = box.h * (0.12 + 0.76 * ry)
    let r = 4.0 + 3.5 * hash(i + 50)
    let sc = scheme(alpha(#233B63, 0.22), alpha(#F8E5B8, 0.38))
    draw.path(sc) {
      path.move(sx, sy - r)
      path.quad(sx + r * 0.18, sy - r * 0.18, sx + r, sy)
      path.quad(sx + r * 0.18, sy + r * 0.18, sx, sy + r)
      path.quad(sx - r * 0.18, sy + r * 0.18, sx - r, sy)
      path.quad(sx - r * 0.18, sy - r * 0.18, sx, sy - r)
      path.close()
    }
  }
}

view overlay {
  let frame = scheme(alpha(#8F6A24, 0.32), alpha(#DFB86B, 0.36))
  draw.rrect(8, 8, box.w - 16, box.h - 16, 14, frame, {outline: 0.9})
}

view keycap {
  if thisKey.role > 0 {
    let trim = scheme(alpha(#8F6A24, 0.26), alpha(#DFB86B, 0.28))
    draw.line(6, 3.5, thisKey.w - 6, 3.5, trim, {width: 0.7})
  }
}

effects {
  popups: on
  press: confetti #DFB86B / #F2CE7E 0.85x 260ms
  keyLight: radialWave #9DC2F0 / #5B89C7 0.7x 460ms
  triggers: return burst space wideRipple
  kinematics: stiffness 240 damping 0.52 sink 2.4pt ripple 55% tilt 2.8deg
  sound: glass pitch 1.05x vol 80% bell chime scale musicBox attack pluck body crystalBowl
  cats: perched
}

layout {
  metrics: height +0pt gap 5pt / 8pt margin 5pt bottom 4pt
  row: symbols toggleLang comma space period return
  marks: ， 。 ？ ！ 、
}

type {
  font: serif regular auto scale 100% / 90% / 102%
}
```

請為下面的需求設計一套有明顯記憶點、配色與結構真正契合題材的 `@meow 8.0` 鍵盤主題：
【我的需求】：
"##;
