# 安全 / Security

發現安全問題請不要開公開 issue，改用 GitHub 的私下回報（Security → Report a vulnerability）。請附上重現步驟與影響範圍；我們會在 7 天內回覆。

Mew 會執行別人分享的程式，所以沙盒是安全邊界。原始碼先經過檢查器（型別、效果、宿主權限、靜態預算），再編成 MBC1 位元組碼；VM 載入前會驗證每個模組。執行時每個事件、每個 tick、每次繪圖都有燃料上限，迴圈的每條回跳邊都要付燃料；用完就回滾這一步的狀態，畫面保留上一幀。記憶體、狀態格數、粒子、繪圖指令、閃爍與音量的上限都在 Rust 裡強制執行，宿主只能收緊。

權限由宿主決定（`crates/meowpuut-script/src/host/table.rs`）：程式永遠讀不到使用者打的字、按鍵身分或標籤；密碼欄位不執行任何程式；腳本沒有網路、行程間通訊、任意檔案或剪貼簿；觸控、存檔、聲音、震動、傾斜等能力只給列出它們的宿主，傾斜還要使用者逐一開啟。能繞過這些規則的輸入都算安全問題。

---

Please do not open a public issue for a security problem. Use GitHub private reporting (Security → Report a vulnerability) with steps to reproduce and the impact; we reply within 7 days.

Mew runs programs that other people share, so the sandbox is the security boundary. Source goes through the checker (types, effects, host grants, static budgets) and compiles to MBC1 bytecode; the VM verifies every module before loading it. Every event, tick and view has a fuel limit and every loop back edge costs fuel; running out rolls that step's state back and keeps the previous frame. Memory, state cells, particles, draw ops, flicker and volume caps are enforced in Rust; a host may only tighten them.

Grants are per host (`crates/meowpuut-script/src/host/table.rs`): programs never see typed text, key identity or labels; password fields run no program; scripts have no network, IPC, arbitrary files or clipboard; touch, save data, sound, haptics and motion are given only to hosts that list them, and motion is opt-in per program. Any input that gets around these rules is a security problem.
