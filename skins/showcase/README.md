# 雨後貓池

`rain_pond.meow` 是一份 `@meow 8.0` 範例主題，可以直接匯入喵撲 App 的主題工坊。它用到底板與鍵帽著色器、`waterPond` 場景，還有自己畫的池畔插畫。

- iOS 上鍵區的動態、著色器和插畫都看得到。Android 目前只顯示配色、鍵帽外框和基礎特效。
- 匯入時會有兩則提醒，可以略過：`W-IMP-004` 和 `W-CON-001`（`koi` 拉到最大時，白天候選高亮的字對比是 4.25，低於 4.5）。
- 匯入後名稱是「自訂主題 #xxxx」，在主題工坊點鉛筆可以改名。

在倉庫根目錄測試：

```sh
cargo test -p meowpuut-kdl --features png-export,motion-decode --test skin_showcase every
```
