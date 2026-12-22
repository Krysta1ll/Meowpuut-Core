# 營運安全（O1）：封鎖、遠端停用、崩潰退路

實作：`crates/meowpuut-kdl/src/safety.rs`；故障注入測試：`crates/meowpuut-kdl/tests/o1_safety.rs`。

## 1. 退路順序
live（`mkd_build_thm` 出的 MDL1）→ still（THM `MODL` 的靜態快照，MDL1 ≤ v2）→ 內建預設。每一層整份通過或整份略過，不做部分重播（MDL1 §3.5 規則 3、4）。

| 情況 | 結果 |
|---|---|
| THM 打不開（格式／版本／雜湊） | 預設（快照在 THM 裡，主機取不到就沒有 still） |
| 主題在封鎖清單 | 預設（封鎖針對主題本身，不退它的 still） |
| 該主題累計未確認啟動 ≥ 4（降級中，見 §3） | 預設 |
| 累計未確認啟動 ≥ 2（降級中，見 §3） | still；每撐過 3／6／12 次降級啟動試一次 live |
| live 清單驗證失敗或用到被停用的 op 類別 | still；still 也不過就預設 |

## 2. 停用清單（本機檔，格式 `mew-deny 1`）
```
mew-deny 1
serial 9              # 單調遞增，主機只換新不換舊；`mkd_deny_check` 的 `out_serial` 回傳該檔的 serial，新檔 serial 必須嚴格大於已存的才取代
theme <64 位 hex>     # THM content_hash，可多行（≤ 4096）
class shader          # shader particle animation path image material glyph
```
空行與 `#` 註解可略過。任何看不懂的行，整份拒收（半套的停用開關比沒有更糟），主機沿用上一份已驗證的清單。基本填色、文字、圖示、貓、A11Y 不屬於任何類別，不能被停用。類別對應見 `OpClass::of`。

下發：本階段只做「主機讀本機檔，交給 `DenyList::parse`」。不接線上服務、不讀金鑰；之後的下發通道只需換「檔案從哪來」。

## 3. 崩潰計數
主機載入主題**前**呼叫 `CrashLedger::begin(theme_hash)`（回傳先前未確認的次數），第一次觸控被接受、或鍵盤被正常收起時呼叫 `confirm(theme_hash, 實際畫出的 tier)`（只叫出又收起、沒碰任何鍵，是正常收起，不算崩潰）。live 的 confirm 清掉該主題的計數；still／default 的 confirm 只抵銷自己這一次的 `begin`，之前 live 崩潰的紀錄保留（計數到 0 才刪整筆）。降級後 live 只在 §3.1 的試探時才再載入，不是每次召喚。帳本最多 7 筆（LRU，≤ 239 位元組），`to_bytes`／`from_bytes` 由主機存在 App Group 的小檔；損毀就當空帳本（只會延遲退路，不會擋打字）。

### 3.1 計數規則與回復路徑
- `n`＝累計未確認啟動數（進程在 confirm 前死掉）。live 的 confirm 清掉整筆紀錄；still／default 的 confirm 只抵銷自己那次的 `begin`，所以**中間成功的啟動不會清零**，計數跨越它們累積。`n ≥ 2` 降級為 still，`n ≥ 4` 降為預設。
- **回復**：降級中每撐過一次（still／default 確認）`streak` +1；`streak` 到 `RETRY_AFTER[level]`（3、6、12）時，下一次 `begin` 回傳 0，讓 `choose` 選 live，記為試探（trial）。試探成功（live confirm）→ 紀錄清空，完全恢復；試探中死掉（下次 `begin` 看到 trial 旗標未清）→ `level` +1（上限 2）、`streak` 歸零、回 still。試探啟動若因清單驗證／停用而根本沒畫 live，不算崩潰也不給分。
- 為什麼是 3／6／12：「次」是一次鍵盤叫出（啟動），不是時間。3 次啟動對一般使用不過是幾分鐘到一天，足以讓被記憶體壓力殺掉兩次的健康主題很快回 live；失敗後加倍再到 12 封頂，一直在 live 崩潰的主題，穩態每 13 次啟動崩一次（12 次撐過的 still＋1 次試探；前兩輪是每 4、7 次），不會每隔一次就來回震盪。不要求零崩潰，只要求崩潰頻率被壓到可忽略。
- **換版回復**：帳本的鍵就是 THM `content_hash`，沒有建置版本鹽。原本的 `CARGO_PKG_VERSION` 鹽是常數（工作區版本從不變動），形同虛設，已拿掉；改用需要 git 的 build.rs 會讓只有原始碼的建置失敗，也不能給靜默預設值，所以不做。換版後的主題最多透過上述 3 次啟動的 live 試探恢復，成本是一次 live 崩潰的風險，比一個脆弱的建置依賴小。
- 帳本格式：`u8 count`，每筆 34 位元組（32 鍵、`n`、`packed`＝streak｜level<<4｜trial<<6）。舊格式（33 位元組）讀作損毀＝空帳本。ABI 不變，主機緩衝仍用 265 位元組。

## 4. 主機掛點（兩端各一個小 hunk）
載入主題的唯一入口：讀清單 → `begin` → 開 THM → 建 live → `choose(Inputs)` → 依 `Tier` 畫。`choose` 的 `still` 由 C2 的快照 FFI 提供（尚未合併時傳 None，結果就是直接預設）。

## 5. 推出順序
1. Core 先出（本包），主機接 `choose` 但清單檔為空、帳本只記不改行為（影子）。
2. 打開崩潰退路（帳本生效）。
3. 打開封鎖清單與類別停用。
4. 線上下發通道。
每一步獨立可回退；任何一步出問題，把該步的讀取關掉即回到上一步。
