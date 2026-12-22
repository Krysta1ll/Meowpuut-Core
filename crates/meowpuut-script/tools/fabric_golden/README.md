# Fabric golden render (PET_OUTFIT §2.5, OUTFITS §1.3)

Renders every fabric snapshot in `../../tests/golden/fabric/src/` (written by
`cargo test -p meowpuut-script shade::tests`, `MEW_BLESS=1` to rewrite) with all four
targets on the Mac GPU and compares each with the Metal image; tolerance 2/255 per channel.

Grid, 128x64, row 0 on top: pixel (x, y), i = x mod 64, j = y;
`uv = (i + 0.5, j + 0.5) * 0.125` cm (0..8 cm), `panel_uv = (i + 0.5, j + 0.5) / 64`, `panel = 0`,
`side = i >= 48`, `cat = j >= 48`. Left half: `mew_fabric_color` (RGBA); right half:
`mew_fabric_relief` as grey.

Targets: MSL through Metal (reference); GLSL ES 3.00 and AGSL through hardware OpenGL 4.1 with a
text shim (no ES/SkSL compiler on macOS); Godot through the Godot 4.7 editor binary on Metal with
a real window (Mobile renderer, canvas_item grid + a spatial compile like the room's template).

```sh
D=crates/meowpuut-script; O=$D/tests/golden/fabric
/Applications/Godot.app/Contents/MacOS/Godot --rendering-driver metal --rendering-method mobile --path $D/tools/fabric_golden/godot \
  -s golden.gd -- "$PWD/$O/src" "$PWD/$O"
swift $D/tools/fabric_golden/render.swift $O/src $O
```
