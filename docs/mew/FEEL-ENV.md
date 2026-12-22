# `feel`、`hint`、`env`（keyboard.theme，C8）

狀態：規範（C8，2026-12-06）。三個區塊都是**資料**，不是程式：主 app 編譯成 THM 的 `FEEL`、`HINT` 與 `MODL` 裡的 env pick 表，鍵盤只照表播放。相關：[THM.md](THM.md) §5、[LANGUAGE.md](LANGUAGE.md) §8.1。語法表在 `meowpuut-script/src/theme_feel.rs`，讀進模型的程式在 `meowpuut-kdl/src/builder/ugc/feel.rs`。

## 1. `feel`
```mew
feel {
  sound: snd:<64 位十六進位 sha-256> gain 80%
  sound: snd:<…>
  haptic: tap 0 0.6 0.4 0.03 buzz 0.04 0.3 0.6 0.05
  cue: letter role character sound 0 haptic 0 volume 70% pitch penta
  cue: return sound 1 haptic 1
}
```
- `sound:` 依出現順序編號（從 0）。同一個檔只在 `ASST` 佔一筆。≤ 20 個。檔案大小由主機量好交給編譯（`ThmCompileOptions::sounds`）；沒給 → `UnknownSound`。
- `haptic:` 每段 `tap|buzz <起點 s> <強度 0–1> <銳度 0–1> <長度 s>`，≤ 16 段、整個圖樣 ≤ 2 s、≤ 8 個。
- `cue:` 事件 `anyKey letter space return delete pick mode`；可加 `role character|utility|accent|space`、`sound N`、`haptic N`、`volume P%`、`pitch fixed|penta`。cue 用到的觸感圖樣 ≤ 100 ms；N 必須存在。≤ 64 條。
- **cue 只依事件與鍵角色**：行內出現 `energy wpm combo hit rand tapCount idleAge pressAge hitAge` 任一字 → `E-TNT-002`。
- 編碼與檢查見 THM.md §5.2；`mkd_thm_open` 另外檢查每個音效的 `asset` 在 `ASST` 內且 `kind == 1`。

## 2. `hint`
```mew
hint {
  rate: 60        # 30 | 60，只對 live 的主題有意義
  motion: live    # 只能要求 live
}
```
`HINT.motion` 由編譯器**推導**（`builder/motion.rs`）：下列任一成立就是 `live`，否則 `event`（0 Hz，反應跑到 horizon 就停）：
1. 主題的 `view` 用 `draw.field`（`field_clock_hz` = 30）；
2. 烘出來的清單裡有 `animated` 的 `LAYER_REGION`（內建或自訂著色器、字景、場景）；
3. 清單或模型裡有 `ANIM_AMBIENT`、live 的 `TIMELINE`、常開的 `EMITTER`；
4. 發出清單時向主機要了時脈（字景：`field_clock_hz` = 12）；
5. 作者寫了 `motion: live`。

作者不能宣告 `event`。`rate` 只在 live 時寫進 `HINT`。

## 3. `env`
```mew
env {
  daypart night: bar #2F2A26 ink #F4EEE8 / #A89E95
  weather rain: accent #4A6FA5
  battery low: pill #7A7068 -> #5A5048 text #FFFFFF
}
```
- 每行：`<軸> <值>: <調色盤欄位組> <該欄位組的 palette 文法>`；調色盤欄位組是 `deck bar pill keys accent wash`，一行同時套用在亮、暗兩個色調（和 `palette { }` 一樣）。
- 軸與值：`daypart` dawn day dusk night；`season` spring summer autumn winter；`weather` clear cloudy rain snow storm fog wind；`temp` cold mild hot；`battery` low medium high full；`charging` off on；`festival` 1–32（主機的節日序號 + 1）；`mode` letters zhuyin keypad symbols numpad；`field` default search email url number。值 0（未知）不挑任何一組。`charging`、`mode`、`field` 在 `MKDEnv` 裡 0 是真值（沒充電／字母／預設），所以由 `MKDEnv.known` 的 bit0／bit1／bit2（`MKD_ENV_KNOWN_POWER/MODE/FIELD`）說明主機有沒有給：沒給（全零 env）就不配中這三軸的任何 pick；bit3–7 必須是 0，Core 收到時忽略、不報錯。其他軸的 0 本來就是未知。
- **一個欄位組只能被一個軸挑**（`E-ENV-001`）：`bar` 被 `daypart` 與 `weather` 同時挑 → 編譯失敗。同一軸可以挑多個值。因此不同軸改的欄位組互不重疊，同時成立的 pick 直接疊加，不會組合爆炸。
- 行內出現打字衍生字 → `E-TNT-002`。
- 建置：`build_keyboard_thm_env(thm, layout, env)`。符合 `env` 的 pick 取代所列欄位組；其餘照主題原樣。`HINT.env_axes` 是用到的軸（主機只對這些軸排「下一個邊界」計時器）。
- 閘門（`E-ENV-002`）：每個 pick 改到的欄位組，文字色對底色 ≥ 4.5:1（WCAG）：keys 的字對鍵面與功能鍵、bar 的墨色對底、pill 的字對上下色。因為欄位組只依一個軸，各個 pick 就是環境的所有角點。

## 4. 閃爍閘門（`E-FLK-001`、`E-FLK-002`、預算 `E-BUD-001`、中止 `E-BUD-002`）
編譯時**量畫出來的像素**，不推算（`meowpuut-kdl` 的 `builder/flash.rs`，WCAG 2.3.1；設計全文在該檔開頭）。
- **量測器**：每個像素一個小狀態（相對亮度的極值，不留任何一幀）。一般閃爍 = 相對亮度 ≥ 10% 的一升一降，較暗那一側 < 0.80；紅閃爍 = 飽和紅（R/(R+G+B) ≥ 0.8，`(R−G−B)·320` 變化 ≥ 20）的同樣一對。面積：33 ms（一個 30 Hz 格）內有 ≥ 11.1% 的畫面像素**往同一個方向**各自做了一次算數的變化才算一個事件；事件交替出現，一秒內 `n` 個事件 = `n/2` 次閃爍（7 個反向變化 = 3.5 次，超過 3）。一升和緊接著的一降永遠是兩個事件；掃過畫面的色帶不會同時佔滿面積，不算。
- **來源（同一張畫面、同一條時間軸）**：對每個 variant（最小與最大的 `VIEW_BOXES`、主 app 回報的前兩個盒子 × 兩種色調；env 的每個 pick 單獨在最小盒的兩種色調各一次）取宿主真正會畫的**最終清單**（含烘好的 `view` backdrop／overlay、scrim、著色器、效果），用 `raster::Rasterizer` 重播，疊上黑與白兩種底後餵進量測器。疊加、混合、漸層、同一下按鍵的多條時間軸、發射器、view 裡的 ambient 位移，都是畫面本身。光柵畫不出來而且會動的東西（作者粒子、未知 op）一律擋下。
- **時間**：事件驅動的來源（timeline、emitter、打字年齡、sin 型 ambient）是解析式的，重播的時刻 = 30 Hz 格點 ∪ 臨界時刻（每一下按鍵及其後 1 ms、每條 timeline 的時長與其 1/4、1/2、3/4、sin 的極值與零點）；旋轉型 ambient 用顯示器的 120 Hz。第一個 variant 掃過兩種打字速度（每下間隔 100 ms 與 250 ms：幾百毫秒的效果在這兩個速度下分別疊四層與兩層，比效果最長的時間還慢就是單獨一下），其他 variant 只用最快的一種。
- **著色器**：不取樣，**證明夠慢，否則拒絕**（`E-FLK-002`，訊息說怎麼改寫成平滑版本；`meowpuut-kdl/src/shader_proof.rs`）。對 `time`／`idleAge`／`transitionAge`（時鐘）的值算區間導數：一秒內亮度的總變化量 TV 必須 ≤ 0.5（推導：超過 3 次閃爍至少要 7 次 ≥ 0.1 的反向變化 = 總變化量 ≥ 0.7，留 0.2 給和其他來源疊加的餘量）；時鐘上的不連續運算（`fract`、`mod`、`floor`、`step`、比較、分支）只在引數是時鐘的**仿射函數**（捲動）時算進「每秒掃過幾次」，其他一律拒絕。通過的著色器讓量測器的步長從 0.1 降到 0.08（吸收漂移）。回應打字的著色器（`energy`、`hitAge` …）在重播裡量，解釋器步數計入預算。
- **會讀時鐘的 view**（`draw.field`）：Core 給 view 的時鐘是 `clock_ms mod 12000`（見 HOSTS §view 時鐘），閘門在 30 Hz 的 360 個 tick 全部烘一遍（相同的清單合併，之後的 variant 取每 12 個 tick 一個）。
- **`motionBg`**：解出的每一格以檔案的原解析度（≤ 480）照 `Cover` 裁進盒子（最小與最大盒、兩種色調），疊在實際底板上（清單用「無圖、黑、白」各重播一次分出圖的上下層，半透明鍵面也算），逐格串流進量測器，至少播 2 秒（短檔多播幾圈，上限 32 圈）。它的閃爍率和鍵盤各 variant 最壞的**相加**（一秒內以各自最壞、不管相位）。
- **解析度**：每個情境先用 1/4 倍做乾跑找出「會變的視窗」（在受影響範圍內畫出的東西的邊界聯集），視窗外不會變、不量；實際重播只畫視窗，倍率取 1、0.5、0.25、0.125 像素／pt 中估計工作量放得下的最細一個（餘裕 4×、2×、1×、1×），用了哪個倍率寫在 `Verdict`。
- **成本**：工作量單位 = 繪製迴圈走過的像素 + 作者著色器的解釋步數 × 其範圍像素 + 每次重播的固定部分 + 量測器走過的像素，各平台相同；`motionBg` 的像素同樣從這份預算扣，而且先留好（檔案要多少事先算得出來），鍵盤的重播用剩下的挑解析度。最粗的解析度可以用完剩下的全部預算，不受各變體份額限制。總預算 `WORK_CAP = 3.2 億`，超過 `E-BUD-001`。呼叫端可傳 `ThmCompileOptions.cancel`（原生給取消 token，只有互動預覽另外給 `deadline_ms`；安裝編譯用 `MKD_THM_NO_DEADLINE`，不因裝置慢被拒；wasm 給 `performance.now` 檢查），被中止回 `E-BUD-002`（沒判定，不是通過）。Core 本身不對任何編譯設牆鐘上限。吞吐量校準與裝置倍率在 `flash.rs` 的 `WORK_CAP` 註解，標「待實機校正」。
- **模型層**（`ops` 的 `ANIM_AMBIENT`、`TIMELINE` 欄位）與 view 清單裡的環境動畫仍先過一道便宜的推算（`pulse`／`hue`／`flicker` 每秒次數、時間軸方向反轉），只用來提早擋掉；放行與否以量測為準。
- **殘留限制**：預算不夠的主題會被拒絕（即使它可能安全）；比所選倍率的一個像素更窄的特徵解析不到；證明不了的著色器會被拒絕（例如用 `fract` 捲動的窄 `smoothstep` 帶）；時鐘 view 在打字情境下只重播週期的前 1.5 秒；`idleAge`／`pressAge`／`transitionAge` 在參考光柵裡是常數。

## 5. `params`
`keyboard.theme` 最多 32 個（其他宿主仍是 12）。型別 `num`、`bool`、`color`、列舉；全部進 `PRMS`。分組標籤還沒有語法。
