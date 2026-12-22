//! Hit testing (LAYOUT.md §4). Everything in `f32`, in the order the contract writes it, so an app that reads
//! `MLY1` and follows §4 lands on the same key at every point (T-14).

use super::{HitMode, KeyBox, Layout};

pub const BUCKET_COLS: usize = 8;
pub const BUCKET_ROWS: usize = 4;
/// v1's `nearest`: a touch outside every key still types the nearest one within this many points.
pub const NEAREST_PT: f32 = 8.0;

/// The point in a key's local frame: `q = R(−angle) · (p − c)`.
pub fn to_local(k: &KeyBox, x: f32, y: f32) -> (f32, f32) {
    let (dx, dy) = (x - k.cx, y - k.cy);
    if k.angle == 0.0 {
        return (dx, dy);
    }
    let (s, c) = k.angle.sin_cos();
    (c * dx + s * dy, -s * dx + c * dy)
}

/// Even-odd crossing test, half-open at the vertices (`(yi > y) != (yj > y)`).
pub fn in_polygon(verts: &[[f32; 2]], x: f32, y: f32) -> bool {
    let mut inside = false;
    let mut j = verts.len() - 1;
    for i in 0..verts.len() {
        let ([xi, yi], [xj, yj]) = (verts[i], verts[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn segment_distance(a: [f32; 2], b: [f32; 2], x: f32, y: f32) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((x - a[0]) * dx + (y - a[1]) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (px, py) = (a[0] + t * dx - x, a[1] + t * dy - y);
    (px * px + py * py).sqrt()
}

fn poly_of<'a>(layout: &'a Layout, k: &KeyBox) -> Option<&'a [[f32; 2]]> {
    if k.poly == super::NO_INDEX {
        return None;
    }
    let [first, count] = layout.polys[usize::from(k.poly)];
    Some(&layout.verts[usize::from(first)..usize::from(first) + usize::from(count)])
}

/// Whether `p` is inside the key's own hit shape.
pub fn key_contains(layout: &Layout, k: &KeyBox, x: f32, y: f32) -> bool {
    if layout.hit_mode == HitMode::Tile {
        let [ax, ay, aw, ah] = k.aabb;
        return x >= ax && x < ax + aw && y >= ay && y < ay + ah;
    }
    let (qx, qy) = to_local(k, x, y);
    match poly_of(layout, k) {
        Some(v) => in_polygon(v, qx, qy),
        None => qx >= k.hit[0] && qx < k.hit[2] && qy >= k.hit[1] && qy < k.hit[3],
    }
}

/// Distance from `p` to the key's hit shape in the key's local frame (0 inside).
pub fn key_distance(layout: &Layout, k: &KeyBox, x: f32, y: f32) -> f32 {
    let (qx, qy) = to_local(k, x, y);
    match poly_of(layout, k) {
        Some(v) => {
            if in_polygon(v, qx, qy) {
                return 0.0;
            }
            let mut best = f32::MAX;
            let mut j = v.len() - 1;
            for i in 0..v.len() {
                best = best.min(segment_distance(v[j], v[i], qx, qy));
                j = i;
            }
            best
        }
        None => {
            let dx = (k.hit[0] - qx).max(0.0).max(qx - k.hit[2]);
            let dy = (k.hit[1] - qy).max(0.0).max(qy - k.hit[3]);
            (dx * dx + dy * dy).sqrt()
        }
    }
}

fn bucket_of(t: &[f32; 4], x: f32, y: f32) -> usize {
    let col = (((x - t[0]) / t[2] * BUCKET_COLS as f32).floor() as i32).clamp(0, BUCKET_COLS as i32 - 1) as usize;
    let row = (((y - t[1]) / t[3] * BUCKET_ROWS as f32).floor() as i32).clamp(0, BUCKET_ROWS as i32 - 1) as usize;
    row * BUCKET_COLS + col
}

/// Fills `buckets` / `bucket_keys`: each key is listed in every bucket its hit AABB, grown by 8 pt, touches;
/// within a bucket by z from high to low, then by slot from high to low (the key drawn on top first).
pub fn build_buckets(layout: &mut Layout) {
    let t = layout.touchable;
    let (cw, rh) = (t[2] / BUCKET_COLS as f32, t[3] / BUCKET_ROWS as f32);
    let mut order: Vec<usize> = (0..layout.keys.len()).collect();
    order.sort_by(|&a, &b| layout.keys[b].z.cmp(&layout.keys[a].z).then(b.cmp(&a)));
    layout.buckets.clear();
    layout.bucket_keys.clear();
    for row in 0..BUCKET_ROWS {
        for col in 0..BUCKET_COLS {
            let (bx0, by0) = (t[0] + col as f32 * cw, t[1] + row as f32 * rh);
            let (bx1, by1) = (bx0 + cw, by0 + rh);
            let start = layout.bucket_keys.len();
            for &i in &order {
                let [x, y, w, h] = layout.keys[i].aabb;
                let (x0, y0, x1, y1) = (x - NEAREST_PT, y - NEAREST_PT, x + w + NEAREST_PT, y + h + NEAREST_PT);
                // The edge buckets reach past `touchable` (a point is clamped into them).
                let left_ok = col == 0 || x1 > bx0;
                let right_ok = col == BUCKET_COLS - 1 || x0 < bx1;
                let top_ok = row == 0 || y1 > by0;
                let bottom_ok = row == BUCKET_ROWS - 1 || y0 < by1;
                if left_ok && right_ok && top_ok && bottom_ok {
                    layout.bucket_keys.push(i as u16);
                }
            }
            layout.buckets.push([start as u16, (layout.bucket_keys.len() - start) as u16]);
        }
    }
}

/// The key at `(x, y)` in view points (§4), or `None`.
pub fn hit_key(layout: &Layout, x: f32, y: f32) -> Option<usize> {
    if layout.hit_mode == HitMode::Tile {
        // Tile: the AABB is the hit rectangle, its seams shared bit for bit with the neighbours'.
        return layout.keys.iter().position(|k| key_contains(layout, k, x, y));
    }
    let t = layout.touchable;
    if !(x >= t[0] && x < t[0] + t[2] && y >= t[1] && y < t[1] + t[3]) {
        return None;
    }
    let [start, count] = layout.buckets[bucket_of(&t, x, y)];
    let list = &layout.bucket_keys[usize::from(start)..usize::from(start) + usize::from(count)];
    if let Some(&i) = list.iter().find(|&&i| key_contains(layout, &layout.keys[usize::from(i)], x, y)) {
        return Some(usize::from(i));
    }
    let mut best: Option<(f32, usize)> = None;
    for &i in list {
        let d = key_distance(layout, &layout.keys[usize::from(i)], x, y);
        if d <= NEAREST_PT && best.is_none_or(|(bd, bi)| d < bd || (d == bd && usize::from(i) < bi)) {
            best = Some((d, usize::from(i)));
        }
    }
    best.map(|(_, i)| i)
}

/// The chevron (`Some(0)`) or an idle item (`Some(1 + index)`) at `(x, y)`.
pub fn hit_item(layout: &Layout, x: f32, y: f32) -> Option<usize> {
    std::iter::once(&layout.chevron).chain(layout.idle.iter()).position(|b| {
        if !b.present() {
            return false;
        }
        let k = KeyBox { cx: b.cx, cy: b.cy, angle: b.angle, ..KeyBox::default() };
        let (qx, qy) = to_local(&k, x, y);
        qx >= b.hit[0] && qx < b.hit[2] && qy >= b.hit[1] && qy < b.hit[3]
    })
}
