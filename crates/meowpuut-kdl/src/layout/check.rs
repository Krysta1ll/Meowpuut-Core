//! Layout checks (LAYOUT.md §8). [`mark_covered`] runs on every resolve (W-LAY-016 sets key `flags` bit3);
//! [`validate`] is the main app's 0.5 pt raster pass: keys that cannot be reached, are too small, or whose hit areas
//! overlap at the same z are rejected. A key under a higher one keeps only what the higher key's hit shape leaves it
//! (the §4 step-3 order), and that remainder must still pass E-LAY-004 / E-LAY-005.

use super::hit::{key_contains, key_distance, NEAREST_PT};
use super::mli::{LayoutInput, SlotClass, SlotRole};
use super::{KeyBox, Layout, LayoutCode, KEY_COVERED};

/// The drawn box's corners on screen.
fn corners(k: &KeyBox) -> [[f32; 2]; 4] {
    let (s, c) = k.angle.sin_cos();
    let (hw, hh) = (k.w / 2.0, k.h / 2.0);
    [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]].map(|[x, y]| [k.cx + c * x - s * y, k.cy + s * x + c * y])
}

/// Separating-axis test of two drawn boxes (both convex): true when they share more than an edge.
fn boxes_overlap(a: &KeyBox, b: &KeyBox) -> bool {
    let (ca, cb) = (corners(a), corners(b));
    for quad in [&ca, &cb] {
        for i in 0..2 {
            let (p, q) = (quad[i], quad[i + 1]);
            let axis = [-(q[1] - p[1]), q[0] - p[0]];
            let proj = |pts: &[[f32; 2]; 4]| {
                pts.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
                    let d = v[0] * axis[0] + v[1] * axis[1];
                    (lo.min(d), hi.max(d))
                })
            };
            let ((a0, a1), (b0, b1)) = (proj(&ca), proj(&cb));
            if a1 <= b0 || b1 <= a0 {
                return false;
            }
        }
    }
    true
}

/// W-LAY-016: a key drawn partly under a key of higher z gets `KEY_COVERED`.
pub fn mark_covered(layout: &mut Layout) {
    let n = layout.keys.len();
    for i in 0..n {
        let covered = (0..n).any(|j| {
            let (a, b) = (&layout.keys[i], &layout.keys[j]);
            b.z > a.z && boxes_overlap(a, b)
        });
        if covered {
            layout.keys[i].flags |= KEY_COVERED;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub code: LayoutCode,
    /// The slot it is about; `None` for the page as a whole.
    pub slot: Option<u16>,
    pub detail: String,
}

/// The 0.5 pt raster step of §8.
pub const RASTER: f32 = 0.5;

/// Most cells a raster may have along one side (2048 pt at 0.5 pt). A theme's hit bounds come from what a stranger wrote:
/// a key whose hit area is larger than a screen is judged on the part that could be touched, never allocated in full.
const MAX_SIDE: usize = 4096;

/// `cols × rows` of the cells of [`RASTER`] points a local hit rectangle `l, t, r, b` takes, each side capped.
fn raster_dims(hit: &[f32; 4]) -> (usize, usize) {
    let side = |lo: f32, hi: f32| (((hi - lo) / RASTER).ceil().max(0.0) as usize).min(MAX_SIDE);
    (side(hit[0], hit[2]), side(hit[1], hit[3]))
}

/// A uniform grid over the touchable rectangle: for each 16 pt cell the keys (in §4 step-3 order) whose hit bounds, grown
/// by the 8 pt of the nearest-key rule, reach it. A point's holders, and any key within 8 pt of it, are in its cell's
/// list, so the raster passes need not ask every key about every 0.5 pt cell.
struct Index {
    x0: f32,
    y0: f32,
    cols: usize,
    rows: usize,
    lists: Vec<Vec<u16>>,
}

const INDEX_CELL: f32 = 16.0;

impl Index {
    fn new(layout: &Layout, order: &[usize]) -> Self {
        let [x0, y0, w, h] = layout.touchable;
        let (cols, rows) = (((w / INDEX_CELL).ceil() as usize).max(1), ((h / INDEX_CELL).ceil() as usize).max(1));
        let mut lists = vec![Vec::new(); cols * rows];
        for &i in order {
            let b = layout.keys[i].aabb;
            let grow = NEAREST_PT + 1.0;
            let c0 = (((b[0] - grow - x0) / INDEX_CELL).floor().max(0.0)) as usize;
            let c1 = (((b[0] + b[2] + grow - x0) / INDEX_CELL).floor().max(0.0) as usize).min(cols - 1);
            let r0 = (((b[1] - grow - y0) / INDEX_CELL).floor().max(0.0)) as usize;
            let r1 = (((b[1] + b[3] + grow - y0) / INDEX_CELL).floor().max(0.0) as usize).min(rows - 1);
            for r in r0..=r1.min(rows - 1) {
                for c in c0..=c1 {
                    lists[r * cols + c].push(i as u16);
                }
            }
        }
        Self { x0, y0, cols, rows, lists }
    }

    fn at(&self, x: f32, y: f32) -> &[u16] {
        let (c, r) = (((x - self.x0) / INDEX_CELL).floor(), ((y - self.y0) / INDEX_CELL).floor());
        if c < 0.0 || r < 0.0 || c as usize >= self.cols || r as usize >= self.rows {
            return &[];
        }
        &self.lists[r as usize * self.cols + c as usize]
    }
}

/// Every key whose own hit shape holds `(x, y)`, in §4 step-3 order (highest z first, then highest slot).
fn holders(layout: &Layout, index: &Index, x: f32, y: f32, out: &mut Vec<usize>) {
    out.clear();
    out.extend(index.at(x, y).iter().map(|&i| usize::from(i)).filter(|&i| key_contains(layout, &layout.keys[i], x, y)));
}

/// Does the key's own hit shape hold an upright (key-local) rectangle of `w × h` points? A rectangle holds exactly
/// its own size; a polygon is rasterised in its local frame.
fn holds_rect(layout: &Layout, k: &KeyBox, w: f32, h: f32) -> bool {
    if k.poly == super::NO_INDEX {
        return k.hit[2] - k.hit[0] >= w && k.hit[3] - k.hit[1] >= h;
    }
    let local = KeyBox { cx: 0.0, cy: 0.0, angle: 0.0, ..*k };
    let (cols, rows) = raster_dims(&k.hit);
    let mut mask = vec![false; cols * rows];
    for r in 0..rows {
        for c in 0..cols {
            let (x, y) = (k.hit[0] + (c as f32 + 0.5) * RASTER, k.hit[1] + (r as f32 + 0.5) * RASTER);
            mask[r * cols + c] = key_contains(layout, &local, x, y);
        }
    }
    mask_holds_rect(&mask, cols, rows, w, h)
}

/// Largest axis-aligned square (in raster cells) inside a mask, by the classic dynamic programme.
fn largest_square(mask: &[bool], cols: usize, rows: usize) -> usize {
    let mut dp = vec![0u16; cols * rows];
    let mut best = 0u16;
    for r in 0..rows {
        for c in 0..cols {
            let i = r * cols + c;
            if !mask[i] {
                continue;
            }
            dp[i] = if r == 0 || c == 0 { 1 } else { 1 + dp[i - 1].min(dp[i - cols]).min(dp[i - cols - 1]) };
            best = best.max(dp[i]);
        }
    }
    usize::from(best)
}

/// Whether a mask (`cols × rows` cells of [`RASTER`] points) holds a `w × h` point rectangle, by 2-D prefix sums.
fn mask_holds_rect(mask: &[bool], cols: usize, rows: usize, w: f32, h: f32) -> bool {
    let (cw, ch) = ((w / RASTER).ceil() as usize, (h / RASTER).ceil() as usize);
    // A threshold of 0 on one axis leaves that axis unchecked (a cell must still be there); the other axis is checked.
    let (cw, ch) = (cw.max(1), ch.max(1));
    if w <= 0.0 && h <= 0.0 {
        return true;
    }
    if cw > cols || ch > rows {
        return false;
    }
    let mut sum = vec![0u32; (cols + 1) * (rows + 1)];
    for r in 0..rows {
        for c in 0..cols {
            let v = u32::from(mask[r * cols + c]);
            sum[(r + 1) * (cols + 1) + c + 1] = v + sum[r * (cols + 1) + c + 1] + sum[(r + 1) * (cols + 1) + c] - sum[r * (cols + 1) + c];
        }
    }
    let full = (cw * ch) as u32;
    (0..=rows - ch).any(|r| {
        (0..=cols - cw).any(|c| {
            let at = |rr: usize, cc: usize| sum[rr * (cols + 1) + cc];
            at(r + ch, c + cw) + at(r, c) - at(r, c + cw) - at(r + ch, c) == full
        })
    })
}

/// What a key actually answers, in its own frame: the cells of its hit rectangle's bounds whose point no key above it
/// (§4 step-3 order) holds and its own shape does. `cols × rows` cells from `(hit_l, hit_t)`.
fn effective_local(layout: &Layout, index: &Index, i: usize) -> (Vec<bool>, usize, usize) {
    let k = &layout.keys[i];
    let (cols, rows) = raster_dims(&k.hit);
    let (s, c) = k.angle.sin_cos();
    let mut mask = vec![false; cols * rows];
    for r in 0..rows {
        for col in 0..cols {
            let (lx, ly) = (k.hit[0] + (col as f32 + 0.5) * RASTER, k.hit[1] + (r as f32 + 0.5) * RASTER);
            let (x, y) = (k.cx + c * lx - s * ly, k.cy + s * lx + c * ly);
            let owner = index.at(x, y).iter().map(|&j| usize::from(j)).find(|&j| key_contains(layout, &layout.keys[j], x, y));
            mask[r * cols + col] = owner == Some(i);
        }
    }
    (mask, cols, rows)
}

/// §8 on one resolved page (E-LAY-002, 003, 004, 005, W-LAY-016). `input` is the request it was solved for.
pub fn validate(layout: &Layout, input: &LayoutInput) -> Vec<Finding> {
    let mut out = Vec::new();
    let n = layout.keys.len();
    let view_w = layout.touchable[2];
    let view_h = layout.touchable[3];
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| layout.keys[b].z.cmp(&layout.keys[a].z).then(b.cmp(&a)));
    let index = Index::new(layout, &order);
    for (i, k) in layout.keys.iter().enumerate() {
        let slot = Some(i as u16);
        let pts = corners(k);
        let (x0, x1) = pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
        let (y0, y1) = pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[1]), b.max(p[1])));
        if x0 < 2.0 || y0 < 2.0 || x1 > view_w - 2.0 || y1 > view_h - 2.0 {
            out.push(Finding { code: LayoutCode::E003, slot, detail: format!("drawn box {x0:.1},{y0:.1}–{x1:.1},{y1:.1}") });
        }
        let s = &input.slots[i];
        let (mw, mh) = match (s.role, s.class) {
            (_, SlotClass::Space) => (96.0, 0.0),
            (_, SlotClass::Return | SlotClass::Delete) => (36.0, 0.0),
            (SlotRole::Character, _) => (28.0, 36.0),
            _ => (0.0, 0.0),
        };
        // D4: the size is measured on what the key answers once the keys above it are subtracted.
        let under_another = layout.keys.iter().any(|o| o.z > k.z && boxes_overlap_aabb(&o.aabb, &k.aabb));
        // A key more than twice the view across is E-LAY-003 already; it is not rastered (a stranger's theme costs bounded time).
        let holds = if gross(layout, k) {
            true
        } else if under_another {
            let (mask, cols, rows) = effective_local(layout, &index, i);
            mask_holds_rect(&mask, cols, rows, mw, mh)
        } else {
            holds_rect(layout, k, mw, mh)
        };
        if !holds || k.w < 22.0 || k.h < 26.0 {
            out.push(Finding { code: LayoutCode::E004, slot, detail: format!("hit {:?} drawn {}×{} (under another: {under_another})", k.hit, k.w, k.h) });
        }
        if k.flags & KEY_COVERED != 0 {
            out.push(Finding { code: LayoutCode::W016, slot, detail: "under a key of higher z".into() });
        }
    }
    // The raster over the whole touchable rectangle (§4 answers anywhere in it, not only over the keys area): per key,
    // the cells of its own hit bounds it owns, and the depth by which same-z hit areas share cells.
    let [tx, ty, _, _] = layout.touchable;
    let mut overlap: std::collections::HashMap<(usize, usize), [i64; 4]> = Default::default();
    let mut hold = Vec::new();
    for i in 0..n {
        if gross(layout, &layout.keys[i]) {
            continue;
        }
        let b = layout.keys[i].aabb;
        let (c0, r0) = (((b[0].max(tx) - tx) / RASTER).floor() as i64, ((b[1].max(ty) - ty) / RASTER).floor() as i64);
        let (c1, r1) = (((b[0] + b[2] - tx) / RASTER).ceil() as i64, ((b[1] + b[3] - ty) / RASTER).ceil() as i64);
        // Only the touchable rectangle can be touched: the part of the hit bounds outside it is not rastered.
        let (c1, r1) = (c1.min(((layout.touchable[2]) / RASTER).ceil() as i64), r1.min(((layout.touchable[3]) / RASTER).ceil() as i64));
        let (cols, rows) = ((c1 - c0).max(1) as usize, (r1 - r0).max(1) as usize);
        let (cols, rows) = (cols.min(MAX_SIDE), rows.min(MAX_SIDE));
        let mut owned = vec![false; cols * rows];
        for r in 0..rows {
            for c in 0..cols {
                let (x, y) = (tx + ((c0 + c as i64) as f32 + 0.5) * RASTER, ty + ((r0 + r as i64) as f32 + 0.5) * RASTER);
                holders(layout, &index, x, y, &mut hold);
                if hold.first() == Some(&i) {
                    owned[r * cols + c] = true;
                }
                if hold.contains(&i) {
                    for &j in hold.iter().filter(|&&j| j > i && layout.keys[j].z == layout.keys[i].z) {
                        let e = overlap.entry((i, j)).or_insert([i64::MAX, i64::MAX, i64::MIN, i64::MIN]);
                        let (ac, ar) = (c0 + c as i64, r0 + r as i64);
                        *e = [e[0].min(ac), e[1].min(ar), e[2].max(ac), e[3].max(ar)];
                    }
                }
            }
        }
        let effective = largest_square(&owned, cols, rows);
        let required = input.slots[i].required;
        if (required && effective < (24.0 / RASTER) as usize) || effective == 0 {
            out.push(Finding {
                code: LayoutCode::E005,
                slot: Some(i as u16),
                detail: format!("largest square it answers is {} pt", effective as f32 * RASTER),
            });
        }
    }
    // E-LAY-002: same-z hit areas overlap by more than 0.5 pt, the depth being the thinner side of the shared cells.
    let mut pairs: Vec<_> = overlap.into_iter().collect();
    pairs.sort_by_key(|(k, _)| *k);
    for ((i, j), [c0, r0, c1, r1]) in pairs {
        let raster_depth = ((c1 - c0 + 1).min(r1 - r0 + 1)) as f32 * RASTER;
        // Convex shapes (rectangles, turned or not, and convex outlines): the real penetration depth. A concave outline
        // keeps the raster's measure.
        let depth = match (world_shape(layout, &layout.keys[i]), world_shape(layout, &layout.keys[j])) {
            (a, b) if is_convex(&a) && is_convex(&b) => penetration(&a, &b).unwrap_or(0.0),
            _ => raster_depth,
        };
        if depth > 0.5 {
            out.push(Finding { code: LayoutCode::E002, slot: Some(i as u16), detail: format!("overlaps slot {j} by {depth} pt") });
        }
    }
    // E-LAY-014: a cat on the bar (or free) must not lie over a key's hit area, nor leave the view. Its canvas is at most
    // `ASPECT` times as wide as it is tall (the classic silhouettes: 米米莫 0.9135, 莫莫 1.0543).
    const ASPECT: [f32; 2] = [0.9135, 1.0543];
    for (who, cat) in layout.cats.iter().enumerate().filter(|(_, c)| c.flags & 1 != 0 && matches!(c.anchor, 0 | 3)) {
        let (hw, hh) = (cat.size * ASPECT[who] / 2.0, cat.size / 2.0);
        let [x, y, w, h] = super::rotated_aabb(cat.cx, cat.cy, [-hw, -hh, hw, hh], cat.angle);
        // The apps' own seats (anchor 0) are clipped by the view by design; a theme's `place` (anchor 3) must stay inside.
        if cat.anchor == 3 && (x < 0.0 || y < 0.0 || x + w > view_w || y + h > view_h) {
            out.push(Finding { code: LayoutCode::E014, slot: None, detail: format!("cat {who} leaves the view: {x:.1},{y:.1} {w:.1}×{h:.1}") });
        }
        for (i, k) in layout.keys.iter().enumerate() {
            if boxes_overlap_aabb(&[x, y, w, h], &k.aabb) {
                out.push(Finding { code: LayoutCode::E014, slot: Some(i as u16), detail: format!("cat {who} lies over this key") });
            }
        }
    }
    // E-LAY-005: no point of the keys area farther than 8 pt from every hit area.
    let [dx, dy, dw, dh] = layout.deck;
    let (cols, rows) = (((dw / RASTER).floor().max(0.0) as usize).min(MAX_SIDE), ((dh / RASTER).floor().max(0.0) as usize).min(MAX_SIDE));
    let in_domain = |x: f32, y: f32| match &layout.domain {
        None => true,
        Some(rects) => rects.iter().any(|r| x >= r[0] && x < r[0] + r[2] && y >= dy + r[1] && y < dy + r[1] + r[3]),
    };
    let mut far = 0u32;
    let mut far_box = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for r in 0..rows {
        for c in 0..cols {
            let (x, y) = (dx + (c as f32 + 0.5) * RASTER, dy + (r as f32 + 0.5) * RASTER);
            if !in_domain(x, y) {
                continue;
            }
            holders(layout, &index, x, y, &mut hold);
            if hold.is_empty() && !index.at(x, y).iter().any(|&k| key_distance(layout, &layout.keys[usize::from(k)], x, y) <= NEAREST_PT) {
                far += 1;
                far_box = [far_box[0].min(x), far_box[1].min(y), far_box[2].max(x), far_box[3].max(y)];
            }
        }
    }
    if far > 0 {
        out.push(Finding { code: LayoutCode::E005, slot: None, detail: format!("{far} cells farther than 8 pt from any key, within {far_box:?}") });
    }
    out
}

/// A key wider or taller than twice the touchable rectangle.
fn gross(layout: &Layout, k: &KeyBox) -> bool {
    k.aabb[2] > 2.0 * layout.touchable[2] || k.aabb[3] > 2.0 * layout.touchable[3]
}

fn boxes_overlap_aabb(a: &[f32; 4], b: &[f32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// The key's hit shape on the view: its outline, or the corners of its hit rectangle (the AABB on a tile page).
fn world_shape(layout: &Layout, k: &KeyBox) -> Vec<[f32; 2]> {
    if layout.hit_mode == super::HitMode::Tile {
        let [x, y, w, h] = k.aabb;
        return vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    }
    let (s, c) = k.angle.sin_cos();
    let local: Vec<[f32; 2]> = if k.poly == super::NO_INDEX {
        vec![[k.hit[0], k.hit[1]], [k.hit[2], k.hit[1]], [k.hit[2], k.hit[3]], [k.hit[0], k.hit[3]]]
    } else {
        let [first, count] = layout.polys[usize::from(k.poly)];
        layout.verts[usize::from(first)..usize::from(first) + usize::from(count)].to_vec()
    };
    local.into_iter().map(|[x, y]| [k.cx + c * x - s * y, k.cy + s * x + c * y]).collect()
}

fn is_convex(p: &[[f32; 2]]) -> bool {
    let n = p.len();
    let mut sign = 0f32;
    for i in 0..n {
        let (a, b, c) = (p[i], p[(i + 1) % n], p[(i + 2) % n]);
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() < 1e-6 {
            continue;
        }
        if sign == 0.0 {
            sign = cross.signum();
        } else if cross.signum() != sign {
            return false;
        }
    }
    true
}

/// The least distance to move one convex shape out of the other along an edge normal (separating-axis test); `None`
/// when they do not overlap.
fn penetration(a: &[[f32; 2]], b: &[[f32; 2]]) -> Option<f32> {
    let mut depth = f32::MAX;
    for shape in [a, b] {
        for i in 0..shape.len() {
            let (p, q) = (shape[i], shape[(i + 1) % shape.len()]);
            let (nx, ny) = (-(q[1] - p[1]), q[0] - p[0]);
            let len = (nx * nx + ny * ny).sqrt();
            if len < 1e-6 {
                continue;
            }
            let proj = |pts: &[[f32; 2]]| pts.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| {
                let d = (v[0] * nx + v[1] * ny) / len;
                (lo.min(d), hi.max(d))
            });
            let ((a0, a1), (b0, b1)) = (proj(a), proj(b));
            let overlap = a1.min(b1) - a0.max(b0);
            if overlap <= 0.0 {
                return None;
            }
            depth = depth.min(overlap);
        }
    }
    Some(depth)
}
