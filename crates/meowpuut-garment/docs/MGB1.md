# MGB1 — the cat body pack the garment baker reads

One file per cat (`assets/outfits/body/mimimo.mgb1`, `momo.mgb1`), written by Meowpuut-Pets
`tools/outfits/export_clip_samples.py`, read by `meowpuut_garment::body::parse` (the reference;
`body::encode` writes the same bytes). Little-endian, `f32`, Godot axes (Y up, the cat faces +Z).
The bytes are an input of the bake hash, so the exporter must be deterministic (fixed vertex
order, no timestamps). Version 2; the baker rejects any other version, and names version 1.

**Units.** Metres: one MGB1 metre is 2.8 scene units (`metres = scene units / 2.8`), the scale
the Pets room puts the cats at. The Godot mount scales a garment ×2.8 under the cat's
`Skeleton3D` (mesh positions, and the bind origins of its spring joints); nothing else in the
chain rescales.

**Two poses.** The *rest pose* is the rig's bind pose (the cats sit); the coat, the bone `rest`
matrices and every garment the baker writes are bound in it. The *dress pose* is the neutral
standing pose garments are cut, placed and draped on: sample 0 of `stand_idle` (the glb's
`stand_idle_loop`), the in-place loop every `stand`-tagged clip starts and ends at, four paws
down; it is a sample of the pack's own clips, never hand-posed. The baker skins the coat into
the dress pose, drapes there, carries the garment back to the rest pose through the inverse of
the blend that skins it, and pose-checks it through every clip (sitting, walking and sleeping
among them).

| field | bytes |
| --- | --- |
| magic `"MGB1"` | 4 |
| version u16 (= 2), cat u8 (0 米米莫, 1 莫莫), zero u8 | 4 |
| coat vertices u32, coat triangles u32 | 8 |
| keep-outs u16, clips u16 | 4 |
| dress pose: clip index u16, sample index u16 (into the clips below) | 4 |
| `body.*` in cm, 12 × f32 in `tables::BODY_NAMES` order (below) | 48 |
| 24 bones in `rig24.py BONES` order: name 16 B NUL-padded, parent i8 (−1 root; a parent comes before its children), 3 zero bytes, rest world matrix 12 × f32 (3 rows of `r r r t`) | 24 × 68 |
| coat positions 3 × f32 per vertex (rest pose, world) | |
| coat skin per vertex: 4 × u8 bone, 4 × u16 weight (sum 65535; unused slots weight 0) | 12 each |
| coat triangles 3 × u32, counter-clockwise seen from outside | |
| 16 placement cylinders in `MOUNTS` order (PET_OUTFIT §3.5), in the dress pose: origin 3 × f32 (`v = 0` on the axis), axis vector 3 × f32 (`v = 1` at origin + axis), reference 3 × f32 (unit, ⟂ axis: where `u = 0.5`), radius f32 (the coat there), turns f32 (the part of a full turn `u = 0..1` spans; negative when `u` grows to the viewer's left, so a mirrored pair such as `side_l` / `side_r` puts the same `u` at mirrored places; on that pair `u < 0.5` is toward the belly, where OUTFITS §2.6 puts the cape's fronts) | 16 × 44 |
| keep-outs: kind u8 (0 ear, 1 eye), bone u8, zero u16, centre 3 × f32 in the bone's rest frame, radius f32 | 20 each |
| clips: name 32 B NUL-padded, samples u16, 60 Hz steps between samples u16, then per sample the 24 bone world matrices 12 × f32 | |

**Measurements.** The pack is the one source of `body.*`: Pets `tools/outfits/body_measure.py`
takes them on the coat skinned into the dress pose (the f32 numbers of this pack), and
`assets/outfits/BODY.toml` is a readable copy written in the same run. Girths are convex-hull
perimeters of coat cross-sections perpendicular to a mount line; lengths run along a mount line.
The stations and bone sets are fixed in that tool's docstring; per cat, not scaled from one cat.

Rules
- The coat is everything a garment may touch (torso, head, ears, legs, tail) as one triangle list;
  it need not be one closed shell, but every triangle faces outward.
- Placement: seen from outside with the axis pointing down, a panel's `+x` runs to the viewer's
  right and `+y` along the axis; the panel origin lands on `(u, v)`; `u` grows to the viewer's right.
- Clips: every clip of the asset gate (125 `anim_next`, gait, pair clips), every 5th frame; at
  30 fps that is 10 steps of 60 Hz between samples.
