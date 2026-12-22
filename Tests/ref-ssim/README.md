# Reference raster vs the iOS Metal replayer, on the Mac (plan C1r)

No device is needed: the iOS app's `Sources/Mdl1*.swift` (pure Metal, plus the glyph atlas, which has an AppKit
path) compile for macOS, and `Mdl1MetalReplayer.renderOffscreen` renders a list on the Mac's GPU.

1. Cases: `cargo run -p meowpuut-kdl --features png-export --example ref_ssim_cases -- <out>` writes, per case, the
   `.mdl`, the reference raster's `.rust.png` and `.args` (the frame the Metal side must replay).
2. Driver: `mdlrender-main.swift` here. Build it with the iOS checkout's committed `Sources/Mdl1*.swift`, except
   `Mdl1KeyboardSurface.swift` (UIKit) and with `Mdl1Animation.swift` cut before its `Swift Mirrors & C Bridge`
   section, plus a static `meowpuut-ffi` (`cargo rustc -p meowpuut-ffi --features kdl --crate-type staticlib`):
   `swiftc -O -o mdlrender -import-objc-header crates/meowpuut-ffi/include/meowpuut.h -Xcc -DMEOWPUUT_KDL
   mdlrender-main.swift <the Sources> libmeowpuut_ffi.a -lc++ -framework Foundation -framework Metal
   -framework CoreGraphics -framework CoreText -framework ImageIO -framework AppKit`
3. `mdlrender render <case>.mdl <out>.png 2 $(cat <case>.args)`, then `mdlrender ssim <rust>.png <metal>.png`
   (the iOS app's own `Mdl1Conformance` SSIM). The driver renders three times because theme shaders compile on a
   background queue and the first frames skip the op (HOSTS.md §6.7).

Result against iOS `mew-i0` @ 5ea00be, scale 2, 240 x 120 pt:

| case | SSIM | note |
|---|---|---|
| `shader_cap` (kind 16, capShader) | 1.0000 | max channel diff 0 |
| `shader_deck_plain` (kind 16, deckShader, sin / smoothstep / mix) | 0.9947 | ±1 in smooth areas, up to 35 on steep gradients |
| `shader_deck_noise` (kind 16, `noise2`) | 0.9759 | the hash is `sin(n) * 43758`: GPU and CPU `sin` differ in the last bits, so the pattern's contours shift. Not closable by the raster |
| `telemetry` (ring, return sweep, space ellipse) | 0.9992 | |
| `emitter`, `timeline`, `grad_conic` | 1.0000 | |
| `clip_path` | 0.668 | iOS `case .clipPath` is empty: the star is not clipped (I2) |
| `transition_fade` | 0.797 | iOS fades each op's alpha, so layers show through each other; the raster fades the finished frame (group opacity) |
| `path_ex_tail` | none | the iOS harness traps on a PATH_EX v3 tail (I2) |
