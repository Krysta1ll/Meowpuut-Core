# 工坊的 C／JNI 介面（`mkd_studio_*`）

狀態：實作（Studio FFI 包，2026-12-06）。只給主 app（`studio` feature）。DTO 與所有 op 在 `crates/meowpuut-studio-api`，網站的 `mew.wasm`（`studio_api::studio`）和 App 共用同一份。

## 呼叫
| C | JNI（`NativeEngine`） | 用途 |
| --- | --- | --- |
| `mkd_studio_request(json, len, out)` | `mkdStudioRequest(json): ByteArray` | 無狀態：來源跟著請求走 |
| `mkd_studio_open(src, len, out_diag, err)` | `mkdStudioOpen(src): Long` | 開一份草稿（session） |
| `mkd_studio_session_request(h, json, len, out)` | `mkdStudioSessionRequest(h, json): ByteArray` | 對草稿的請求 |
| `mkd_studio_close(h)` | `mkdStudioClose(h)` | 關草稿（NULL／0 可以） |

- 答案一律是 JSON，放在 `MKDBuffer`（C，用 `mkd_free_buffer` 釋放）或 `ByteArray`（JNI）。**每個回傳碼都附文件**：被拒的請求也寫出說明原因的文件。
- 碼：`0` 成功；`-1` 參數錯（NULL、長度）；`-6` 內部 panic（被攔下）；`MKD_E_STUDIO_REQUEST` `-40` 請求格式錯、未知 op、缺欄位；`MKD_E_STUDIO_EDIT` `-41` 編輯被拒（文字沒變，文件的 `error.fix` 說怎麼修）；`MKD_E_STUDIO_OPEN` `-43` 草稿的來源沒過檢查（文件 `{"diagnostics": […]}`）。
- JNI：非 0 的碼丟 `IllegalArgumentException`，訊息 `<函式>: code=<碼> <文件 JSON>`。
- 草稿不是執行緒安全：同一個 handle 的呼叫不可重疊。每份答案帶 `revision`（每次被接受的變更加 1），宿主用它當快取鍵。

## op（請求的 `op`）
無狀態與草稿都有（草稿用自己的文字，`imported` 預設是開啟時的來源）：
- `apply`：`edits: [...]`（`role`、`keycap`、`key_prop`、`drop_place`、`line`、`open_param`、`set_param`、`move_view_node`），答案 `{ok, source, patches, inverse, written}`。`key_prop` 的 `sel` 只有 `{"by":"row","n":N}` 與 `{"by":"half","side":"left|right"}`。沒有寫 `slot=r.c` 規則的編輯（2026-12-09 拿掉 `place`、`nudge`、`key_prop` 的 `by: slot`）：頂層的 `slot=` 規則 Core 一律不套用（LAYOUT.md §14.2），工坊自己把移動的鍵寫進那一頁的 `for page <id>` 區塊；`drop_place {row, col}` 留著，用來刪掉舊工坊寫的頂層 `place slot=r.c` 行。
- `parts`、`parts_at {offset}`、`source_map {part, role?}`、`diagnose`（含修法與給 AI 的修復提示）、`changed`。
- `schema`：能力目錄（theme_keys 的每個鍵與它的控制項狀態）。
- `layout_check {boxes, view}`：E-LAY-002/003/004/006/008。
- `replay {needs, replayer, situation?}`：擴充套件如何畫這份主題，`playback` ∈ `full | full_system_sound | static_snapshot | keep_style_on_grid | builtin_default`，加 `reasons`。

**要建構器的 op**（`view: [寬, 高]` 必填，寬 200–2000；`idiom?` = `phone`（預設）｜`landscape`｜`pad`；解版面用寬度，高度先保留）。草稿編不過不是請求錯誤：碼 0，文件 `{"ok": false, "error": "…"}`，工坊維持上一個能編譯的版本。缺 `view` 才是 `-40`。
- `arrange`：請求 `{"op":"arrange","source":"…","view":[393,260]}`；答案 `{"ok":true,"keys":[{"part":"key:0.0","role":"character|space|return|delete|other","cx","cy","w","h","angle","z","hit":[[x,y]×4]}],"dropped_cells":0,"issues":[{"code":"E-LAY-002","level":"error|warning","parts":["key:0.1"],"detail","fix"}]}`。`issues` 是引擎對這一頁的檢查，等級照 `LayoutCode::is_error`（疊層 W-LAY-016 是 warning）。
- `pick`：請求 `{"op":"pick","source":"…","view":[393,260],"x":78.6,"y":160.0}`（`view` 要與 `arrange` 相同；`x`、`y` 缺一就是 `-40`）；答案 `{"ok":true,"hits":[{"part_id":"key:1.1","role":"keys|util|space|accent|null","z":0}]}`，例（393 寬，鍵 1.1 的中心）：`{"hits":[{"part_id":"key:1.1","role":"keys","z":0},{"part_id":"deck","role":null,"z":0}],"ok":true}`，由上到下：鍵（z 高者先）→ `chevron`｜`idle` → `cats` → `candidates`、`bar`（點到候選列時兩個都回，先格子後玻璃）→ `deck`。每個 id 都在 `parts` 目錄裡，`source_map` 對得到來源行；`key:` 以外的鍵 id 不另列在目錄。
- `matrix`：同樣的請求；答案 `{"ok":true,"issues":[…]}`，加上 E-LAY-001/006/007/008/009 與 W-LAY-010–013（快速矩陣，只列主題比純格線多出來的）。
- `cost`：請求 `{"op":"cost","source":"…"}`；答案 `{"ok":true,"lines":[{"what":"draw ops (light)","part":null,"used":812,"limit":65535,"over":false,"corner":null}],"over":["…"]}`。超出預算的草稿不降級：該行 `over:true`，編譯也會以 `E-BUD` 拒絕。草稿編不過時沒有成本可報：碼 0，`{"ok":false,"error":"…"}`，沒有 `lines`／`over`（宿主不可把它當成「成本為零」）。
- `feel`：請求 `{"op":"feel","source":"…"}`；答案 `{"ok":true,"sounds":0,"haptics":0,"cues":[{"event","role","sound","haptic","volume","pitch"}],"hint":{"idle_hz":0,"env_axes":0,"field_clock_hz":0}}`。播放歸宿主。
- `layout_unhonoured`：請求 `{"op":"layout_unhonoured","source":"…"}`（不用 `view`）；答案 `{"ok":true,"rules":[{"what":"bar","kind":"arc","scope":null},{"what":"cat","cat":"莫莫","kind":"anchor","scope":{"form":"zhuyin"}},{"what":"idle","item":"undo","scope":{"form":"page","page":3}}]}`：鍵盤不照做的版型規則（LAYOUT.md §14.6）。`scope` 是規則所在的 `for` 區塊：頂層 `null`，否則 `form` 是 `zhuyin`｜`keypad`｜`symbols`｜`numpad`｜`pad`｜`landscape`｜`float`｜`page`（`page` 另帶頁號 `page`）。這是值，不是給使用者看的字：App 用自己的繁簡中文說，例如「注音版面」「第 3 頁」。來源或 `layout {}` 解不開：`{"ok":false,"error":"…"}`（版型錯另帶來源檔的 `line`）。
- `share_source`：請求 `{"op":"share_source","source":"…"}`（不用 `view`）；答案 `{"ok":true,"source":"…"}`：分享用的來源，拿掉 `surface` 的媒體行（`motionBg`、`spaceMark`、`leftEnd`、`rightEnd`）。分享（`.meow` 檔、MPT3 碼、分享面板）不帶媒體檔，收到的手機量不到 `motionBg` 的影格，編譯會被閃爍檢查（E-FLK-001）拒絕，整個程式都用不了；拿掉這幾行，收方編得出整個程式，只是沒有動圖。每條分享路徑都先問這個 op 再送出。來源解不開：`{"ok":false,"error":"…"}`（這時照原樣分享，它本來就編不過）。
- `received_source`：請求 `{"op":"received_source","source":"…","have":["<64 hex>"]}`（不用 `view`）；答案 `{"ok":true,"source":"…","named":["<64 hex>"]}`：匯入時要留下的來源，只拿掉這台裝置沒有檔案的媒體行，`have` 裡有的照留，其他一個位元組都不動。`named` 是來源點到的檔案；先用空的 `have` 問，`named` 裡有本機找得到的，再帶著它們問一次。每條匯入路徑都在安裝和編譯前問，對方沒先拿掉也不會賠上整個程式；工坊程式碼頁的「複製」照編輯器的文字原樣；「套用」也問這個 op，`have` 放草稿自己的檔案，所以複製自己的程式再貼回來一行都不會少，貼別人的只少沒有檔案的那幾行。來源解不開：`{"ok":false,"error":"…"}`；`have` 不是 64 位十六進位是 `-40`。
- `import_slot`：匯入要裝到哪裡，才不會蓋掉使用者改過的主題。請求 `{"op":"import_slot","theme_json":"…","program":"…"|null,"name":"…"?,"installed":[{"id","theme_json","program":"…"|null}]}`（不用 `view`）。`theme_json` 是 `import_theme` 轉出來的（`.mptheme` 用 inspect 的 `theme`）；MPT2 碼和 JSON 配方改給原文 `text`。`program` 是匯入後會留在主題旁的程式（原始碼或版型規則，沒有就 `null`），比對時逐位元組算。`name` 只給 App 內建、有自己名字的主題。`installed` 列主題資料夾裡的每一款：`theme.json` 原文加上現在留著的程式；讀不到的也要列（`theme_json` 給空字串），它的 id 才不會被拿去用。答案 `{"ok":true,"id","name","theme_json","reuse","warnings":[…]}`：`reuse` 為真，`id` 那款就是這次匯入會得到的東西，直接用，不必安裝；為假，把 `theme_json` 照原樣用 `install_dir` 裝成新的一款，`id` 保證沒人用。內容不能裝：`{"ok":false,"code":<MPS_E_*>,"error":"…"}`。Core 的匯入 id 是設計參數的雜湊，不含名字和 `for` 區塊裡的規則，所以 `mps_theme_import_ai_text`、`mps_theme_install_package` 直接安裝會換掉同 id 的那款；匯入一律先問這個 op。工坊存檔照舊用 `install_dir` 更新自己那款。
- Android 不需要新的 JNI 入口：這些 op 走現有的 request。`schema` 的答案多一個 `ops`，列出每個 op 的請求欄位與答案鍵。

只有草稿有：`set_source {text}`（壞文字不採用，`accepted:false` 加診斷）、`undo`、`redo`、`source`。
