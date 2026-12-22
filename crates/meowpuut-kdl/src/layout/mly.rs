//! `MLY1` (LAYOUT.md §3.2): a resolved page as both apps read it. [`encode`] writes it, [`decode`] is the reading side
//! every consumer goes through (the app's hit test and the T-14 conformance read the bytes, never the solver's structs).

use super::wire::{section, Reader, Writer};
use super::{BoxItem, CatItem, HitMode, KeyBox, Layout, LayoutError, Style, NO_INDEX};

pub const MLY1_HEADER: usize = 408;
pub const MLY1_KEY: usize = 76;
pub const BOX_SIZE: usize = 40;
pub const CAT_SIZE: usize = 20;
const BUCKETS: usize = super::hit::BUCKET_COLS * super::hit::BUCKET_ROWS;

fn put_box(w: &mut Writer, b: &BoxItem) {
    w.f32s(&[b.cx, b.cy, b.w, b.h, b.angle]);
    w.f32s(&b.hit);
    w.u8(b.shape);
    w.u8(b.flags);
    w.u16(b.style);
}

fn get_box(r: &mut Reader<'_>) -> Result<BoxItem, LayoutError> {
    Ok(BoxItem {
        cx: r.f32()?,
        cy: r.f32()?,
        w: r.f32()?,
        h: r.f32()?,
        angle: r.f32()?,
        hit: r.f32x4()?,
        shape: r.u8()?,
        flags: r.u8()?,
        style: r.u16()?,
    })
}

pub fn encode(l: &Layout) -> Vec<u8> {
    let mut w = Writer::with_capacity(MLY1_HEADER + MLY1_KEY * l.keys.len() + 8 * l.verts.len() + 256);
    w.bytes(b"MLY1");
    w.u16(1);
    w.u16(MLY1_HEADER as u16);
    w.u32(0); // byte_len, patched below
    w.u16(l.keys.len() as u16);
    w.u16(MLY1_KEY as u16);
    w.u64(l.layout_id);
    w.u8(l.hit_mode as u8);
    w.u8(l.flags);
    w.u8(l.row_count);
    w.u8(0);
    w.f32(l.wanted_h);
    w.f32(l.min_h);
    w.f32s(&l.deck);
    w.f32s(&l.bar);
    w.f32s(&l.glass_band);
    w.f32s(&l.touchable);
    w.f32s(&l.row_centers);
    put_box(&mut w, &l.chevron);
    for b in &l.idle {
        put_box(&mut w, b);
    }
    for c in &l.cats {
        w.f32s(&[c.cx, c.cy, c.size, c.angle]);
        w.u8(c.anchor);
        w.u8(c.flags);
        w.u16(c.anchor_index);
    }
    let offsets_at = w.len();
    for _ in 0..9 {
        w.u32(0);
    }
    debug_assert_eq!(w.len(), MLY1_HEADER);
    for k in &l.keys {
        w.f32s(&[k.cx, k.cy, k.w, k.h, k.angle]);
        w.f32s(&k.hit);
        w.f32s(&k.aabb);
        w.f32s(&k.balloon);
        w.f32(k.shape_param);
        w.u8(k.shape);
        w.u8(k.pop_dir);
        w.u8(k.legend_mode);
        w.u8(k.flags);
        w.u16(k.style);
        w.u16(k.slot);
        w.u16(k.poly);
        w.u16(k.z);
    }
    let off_polys = w.len();
    for p in &l.polys {
        w.u16(p[0]);
        w.u16(p[1]);
    }
    let off_verts = w.len();
    for v in &l.verts {
        w.f32s(v);
    }
    let off_buckets = w.len();
    for b in &l.buckets {
        w.u16(b[0]);
        w.u16(b[1]);
    }
    let off_bucket_keys = w.len();
    for &k in &l.bucket_keys {
        w.u16(k);
    }
    w.pad4();
    let off_styles = w.len();
    for s in &l.styles {
        w.u16(s.fill_tok);
        w.u16(s.ink_tok);
        w.u16(s.legend_q8);
        w.u16(s.style_flags);
    }
    let end = w.len() as u32;
    w.put_u32_at(8, end);
    let words = [
        off_polys,
        l.polys.len(),
        off_verts,
        l.verts.len(),
        off_buckets,
        off_bucket_keys,
        l.bucket_keys.len(),
        off_styles,
        l.styles.len(),
    ];
    for (i, v) in words.into_iter().enumerate() {
        w.put_u32_at(offsets_at + 4 * i, v as u32);
    }
    w.buf
}

/// Reads an `MLY1` (untrusted: the app may hand one back from its own cache).
pub fn decode(b: &[u8]) -> Result<Layout, LayoutError> {
    let mut r = Reader::at(b, 0);
    r.magic(b"MLY1")?;
    if r.u16()? != 1 {
        return Err(LayoutError::Version);
    }
    if r.u16()? as usize != MLY1_HEADER {
        return Err(LayoutError::StructSize);
    }
    let byte_len = r.u32()? as usize;
    if byte_len != b.len() {
        return Err(LayoutError::Truncated);
    }
    let key_count = usize::from(r.u16()?);
    if r.u16()? as usize != MLY1_KEY {
        return Err(LayoutError::StructSize);
    }
    let layout_id = r.u64()?;
    let hit_mode = match r.u8()? {
        0 => HitMode::Tile,
        1 => HitMode::Poly,
        _ => return Err(LayoutError::Input("hit_mode")),
    };
    let flags = r.u8()?;
    let row_count = r.u8()?;
    r.zero_u8()?;
    if layout_id == 0 || !(1..=8).contains(&row_count) || flags & !0x0F != 0 || key_count == 0 || key_count > super::mli::MAX_SLOTS {
        return Err(LayoutError::Input("MLY1 header"));
    }
    let wanted_h = r.f32()?;
    let min_h = r.f32()?;
    let deck = r.f32x4()?;
    let bar = r.f32x4()?;
    let glass_band = r.f32x4()?;
    let touchable = r.f32x4()?;
    let mut row_centers = [0f32; 8];
    for c in &mut row_centers {
        *c = r.f32()?;
    }
    let chevron = get_box(&mut r)?;
    let mut idle = [BoxItem::default(); 4];
    for b in &mut idle {
        *b = get_box(&mut r)?;
    }
    let mut cats = [CatItem::default(); 2];
    for c in &mut cats {
        *c = CatItem {
            cx: r.f32()?,
            cy: r.f32()?,
            size: r.f32()?,
            angle: r.f32()?,
            anchor: r.u8()?,
            flags: r.u8()?,
            anchor_index: r.u16()?,
        };
    }
    let off_polys = r.u32()?;
    let poly_count = r.u32()? as usize;
    let off_verts = r.u32()?;
    let vert_count = r.u32()? as usize;
    let off_buckets = r.u32()?;
    let off_bucket_keys = r.u32()?;
    let bucket_key_count = r.u32()? as usize;
    let off_styles = r.u32()?;
    let style_count = r.u32()? as usize;
    if poly_count > key_count + 8 || vert_count > 64 * (key_count + 8) || bucket_key_count > BUCKETS * key_count || style_count > 0xFFFF {
        return Err(LayoutError::Input("MLY1 counts"));
    }
    let keys_end = MLY1_HEADER + MLY1_KEY * key_count;
    // The sections follow one another in this order: no overlap, each inside `byte_len`.
    let p = section(off_polys, 4 * poly_count, byte_len)?;
    let v = section(off_verts, 8 * vert_count, byte_len)?;
    let bk = section(off_buckets, 4 * BUCKETS, byte_len)?;
    let bkeys = section(off_bucket_keys, 2 * bucket_key_count, byte_len)?;
    let st = section(off_styles, 8 * style_count, byte_len)?;
    if p < keys_end || v < p + 4 * poly_count || bk < v + 8 * vert_count || bkeys < bk + 4 * BUCKETS || st < bkeys + 2 * bucket_key_count {
        return Err(LayoutError::Section);
    }
    let mut r = Reader::at(b, MLY1_HEADER);
    let mut keys = Vec::with_capacity(key_count);
    for i in 0..key_count {
        let k = KeyBox {
            cx: r.f32()?,
            cy: r.f32()?,
            w: r.f32()?,
            h: r.f32()?,
            angle: r.f32()?,
            hit: r.f32x4()?,
            aabb: r.f32x4()?,
            balloon: [r.f32()?, r.f32()?],
            shape_param: r.f32()?,
            shape: r.u8()?,
            pop_dir: r.u8()?,
            legend_mode: r.u8()?,
            flags: r.u8()?,
            style: r.u16()?,
            slot: r.u16()?,
            poly: r.u16()?,
            z: r.u16()?,
        };
        let shape_ok = k.shape <= 7 || k.shape == super::SHAPE_PATH;
        let poly_ok = k.poly == NO_INDEX || usize::from(k.poly) < poly_count;
        let style_ok = k.style == NO_INDEX || usize::from(k.style) < style_count;
        let hit_ok = k.hit[0] < 0.0 && k.hit[2] > 0.0 && k.hit[1] < 0.0 && k.hit[3] > 0.0;
        if usize::from(k.slot) != i || !shape_ok || !poly_ok || !style_ok || k.pop_dir > 3 || k.legend_mode > 1 || !hit_ok {
            return Err(LayoutError::Input("MLY1 key"));
        }
        if !(-std::f32::consts::PI..=std::f32::consts::PI).contains(&k.angle) {
            return Err(LayoutError::Input("MLY1 key angle"));
        }
        keys.push(k);
    }
    let mut r = Reader::at(b, p);
    let mut polys = Vec::with_capacity(poly_count);
    for _ in 0..poly_count {
        let (first, count) = (r.u16()?, r.u16()?);
        if !(3..=64).contains(&count) || usize::from(first) + usize::from(count) > vert_count {
            return Err(LayoutError::Input("MLY1 poly"));
        }
        polys.push([first, count]);
    }
    let mut r = Reader::at(b, v);
    let mut verts = Vec::with_capacity(vert_count);
    for _ in 0..vert_count {
        verts.push([r.f32()?, r.f32()?]);
    }
    let mut r = Reader::at(b, bk);
    let mut buckets = Vec::with_capacity(BUCKETS);
    for _ in 0..BUCKETS {
        let (start, count) = (r.u16()?, r.u16()?);
        if usize::from(start) + usize::from(count) > bucket_key_count {
            return Err(LayoutError::Input("MLY1 bucket"));
        }
        buckets.push([start, count]);
    }
    let mut r = Reader::at(b, bkeys);
    let mut bucket_keys = Vec::with_capacity(bucket_key_count);
    for _ in 0..bucket_key_count {
        let k = r.u16()?;
        if usize::from(k) >= key_count {
            return Err(LayoutError::Input("MLY1 bucket key"));
        }
        bucket_keys.push(k);
    }
    let mut r = Reader::at(b, st);
    let mut styles = Vec::with_capacity(style_count);
    for _ in 0..style_count {
        styles.push(Style { fill_tok: r.u16()?, ink_tok: r.u16()?, legend_q8: r.u16()?, style_flags: r.u16()? });
    }
    if touchable[2] <= 0.0 || touchable[3] <= 0.0 {
        return Err(LayoutError::Input("MLY1 touchable"));
    }
    Ok(Layout {
        layout_id,
        hit_mode,
        flags,
        row_count,
        wanted_h,
        min_h,
        deck,
        bar,
        glass_band,
        touchable,
        row_centers,
        chevron,
        idle,
        cats,
        keys,
        polys,
        verts,
        buckets,
        bucket_keys,
        styles,
        cell_plan: None,
        input: None,
        domain: None,
        cat_ruled: [false; 2],
    })
}
