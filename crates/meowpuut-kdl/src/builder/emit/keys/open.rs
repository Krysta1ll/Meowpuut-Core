//! Open keys (`keycap legend: bits`): legends cut as pixel masks into the deck's paper, without a keycap.

use super::*;

/// One legend's ink on its grid of bits and its halo on the same grid (the ink included), where the grid's top left
/// stands: what is drawn, and what the near things and the sun or moon cut.
pub(crate) struct LegendMask {
    x: f32,
    y: f32,
    bit: f32,
    cols: usize,
    rows: usize,
    ink: Vec<bool>,
    halo: Vec<bool>,
}

impl LegendMask {
    /// `cells` (row, column) on a grid of `rows × cols` with `pad` bits of room round the ink each way, its top left at
    /// (`x`, `y`); the halo is every bit within `reach` of the ink (Chebyshev 1 for the hand-cut legends, as the
    /// replayers grow `halo_bits`; the circle of √10 for type, Android `GlyphKeyPainter.label`).
    fn new(x: f32, y: f32, bit: f32, cols: usize, rows: usize, cells: impl Iterator<Item = (usize, usize)>, round: bool) -> Self {
        let mut ink = vec![false; cols * rows];
        for (r, c) in cells {
            ink[r * cols + c] = true;
        }
        let reach: i64 = if round { 3 } else { 1 };
        let mut halo = ink.clone();
        for r in 0..rows {
            for c in 0..cols {
                if !ink[r * cols + c] {
                    continue;
                }
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        let (rr, cc) = (r as i64 + dy, c as i64 + dx);
                        if (!round || dx * dx + dy * dy <= 10) && (0..rows as i64).contains(&rr) && (0..cols as i64).contains(&cc) {
                            halo[rr as usize * cols + cc as usize] = true;
                        }
                    }
                }
            }
        }
        Self { x, y, bit, cols, rows, ink, halo }
    }

    /// The centre of bit (`r`, `c`), in points.
    fn centre(&self, r: usize, c: usize) -> (f64, f64) {
        (f64::from(self.x + (c as f32 + 0.5) * self.bit), f64::from(self.y + (r as f32 + 0.5) * self.bit))
    }

    /// Whether any of it lies on the sun or moon.
    fn eclipsed(&self, e: &meowpuut_glyph::Eclipse) -> bool {
        (0..self.rows).any(|r| (0..self.cols).any(|c| self.halo[r * self.cols + c] && { let (x, y) = self.centre(r, c); e.covers(x, y) }))
    }

    /// The bits `keep` says, as `PIXEL_BITS` in `color` (tiled 64 × 64, the op's largest).
    fn emit(&self, enc: &mut Encoder, color: u32, keep: impl Fn(usize, usize) -> bool) {
        for r0 in (0..self.rows).step_by(64) {
            for c0 in (0..self.cols).step_by(64) {
                let (rows, cols) = ((self.rows - r0).min(64), (self.cols - c0).min(64));
                let mut bits = [0u8; 512];
                let mut any = false;
                for r in 0..rows {
                    for c in 0..cols {
                        if keep(r0 + r, c0 + c) {
                            let i = r * cols + c;
                            bits[i / 8] |= 0x80 >> (i % 8);
                            any = true;
                        }
                    }
                }
                if any {
                    let (x, y) = (self.x + c0 as f32 * self.bit, self.y + r0 as f32 * self.bit);
                    enc.pixel_bits(x, y, self.bit, color, 0, cols as u8, rows as u8, 0, 0, &bits[..(rows * cols).div_ceil(8)]);
                }
            }
        }
    }

    /// Ink with its halo of paper. On the sun or moon the halo stays off and the ink turns to paper, so the type is cut
    /// out of the disc (legacy `Eclipse`; the disc shows round it as round the rest of the land's type).
    fn emit_haloed(&self, enc: &mut Encoder, ink: u32, paper: u32, eclipse: Option<&meowpuut_glyph::Eclipse>) {
        let on = |r: usize, c: usize| eclipse.is_some_and(|e| { let (x, y) = self.centre(r, c); e.covers(x, y) });
        let at = |r: usize, c: usize| r * self.cols + c;
        self.emit(enc, paper, |r, c| self.halo[at(r, c)] && !on(r, c));
        self.emit(enc, ink, |r, c| self.ink[at(r, c)] && !on(r, c));
        if eclipse.is_some() {
            self.emit(enc, paper, |r, c| self.ink[at(r, c)] && on(r, c));
        }
    }
}

/// `text` in the built-in pixel type (`meowpuut_glyph`'s MPGT, the geometry of `page::say`), its middle at (`cx`, `cy`),
/// `bit` points to a pixel, with its round halo. Each character the type lacks is added to `missing` with its centre,
/// for the hosts' own pixel face (`GLYPH_RUN` on atlas 1). `None` when nothing of it is in the type.
pub(crate) fn type_mask(text: &str, cx: f32, cy: f32, bit: f32, snap: impl Fn(f32) -> f32, missing: &mut Vec<(u32, f32, f32)>) -> Option<LegendMask> {
    use meowpuut_glyph::page::advance;
    let table = meowpuut_glyph::GlyphTable::builtin();
    let m = table.metrics;
    let width: i64 = text.chars().map(|ch| advance(&table, ch) as i64).sum();
    let (ox, oy) = (snap(cx - width as f32 * bit / 2.0), snap(cy - f32::from(m.body_h) * bit / 2.0));
    let mut cells = Vec::new();
    let mut pen = 0i64;
    for ch in text.chars() {
        let adv = advance(&table, ch) as i64;
        if !ch.is_whitespace() {
            match table.get(ch) {
                Some(g) => {
                    let (left, top) = (pen + i64::from(g.x0), i64::from(m.body_top) - i64::from(g.y0));
                    for row in 0..u32::from(g.h) {
                        for col in 0..u32::from(g.w) {
                            if g.bit(col, row) {
                                cells.push((top + i64::from(row), left + i64::from(col)));
                            }
                        }
                    }
                }
                None => missing.push((u32::from(ch), ox + (pen as f32 + adv as f32 / 2.0) * bit, oy + f32::from(m.body_h) * bit / 2.0)),
            }
        }
        pen += adv;
    }
    let (r0, c0) = cells.iter().fold((i64::MAX, i64::MAX), |(r, c), &(rr, cc)| (r.min(rr), c.min(cc)));
    let (r1, c1) = cells.iter().fold((i64::MIN, i64::MIN), |(r, c), &(rr, cc)| (r.max(rr), c.max(cc)));
    if cells.is_empty() {
        return None;
    }
    const PAD: i64 = 3;
    let (cols, rows) = ((c1 - c0 + 1 + 2 * PAD) as usize, (r1 - r0 + 1 + 2 * PAD) as usize);
    let (x, y) = (ox + (c0 - PAD) as f32 * bit, oy + (r0 - PAD) as f32 * bit);
    Some(LegendMask::new(x, y, bit, cols, rows, cells.into_iter().map(|(r, c)| ((r - r0 + PAD) as usize, (c - c0 + PAD) as usize)), true))
}

/// A character the built-in pixel type lacks, in the hosts' own pixel face (`GLYPH_RUN` on atlas 1: a host sets a
/// codepoint the atlas misses from its bundled Cubic 11 / Fusion Pixel 12, MDL1.md) with the run's halo of paper, centred
/// on (`x`, `y`) at `bit` points a pixel: never plain type over the land.
pub(crate) fn emit_pixel_char(enc: &mut Encoder, cp: u32, x: f32, y: f32, bit: f32, ink: u32, paper: u32) {
    enc.glyph_run(12.0 * bit, ink, paper, 1, 4, 1, 1, true, 0.0, &[(cp, x, y)]);
}

/// The size of a bit of type set in a key: about 1.25× the label's size (iOS `GlyphKeyFace` 140-147), a whole number of
/// device pixels and at least a point, the run no wider than `room` (Android `GlyphKeyPainter`: it fits `w - 8`).
pub(crate) fn type_bit(text: &str, label_pt: f32, room: f32, scale: f32) -> f32 {
    let table = meowpuut_glyph::GlyphTable::builtin();
    let width = meowpuut_glyph::page::text_width(&table, text, 1) as f32;
    let s = scale.max(1.0);
    let least = s.ceil();
    let mut n = (label_pt * 1.25 / 12.0 * s).round().max(least);
    while n > least && width * n / s > room {
        n -= 1.0;
    }
    n / s
}

/// Open keys with hand-cut legends (`keycap { legend: bits <pt> }`, iOS `GlyphOpenFace`): no cap, the legend in ink with
/// a halo of paper that the land vanishes under (bits of `legend` pt, 2 or 1 where they do not fit, a one-bit halo); in a
/// pixel theme every other label and every hint is set in the built-in pixel type with its round halo, never in plain
/// type over the land. The space bar is a rule with turned-up ends (`space: rule`); the return key a stepped plate in the
/// accent, its legend in paper (`return: plate`). A held key turns to an ink plate inside a paper rim (legacy
/// `GlyphKeyArt` pressed); the space bar too. By day what is near (`near`) goes over the keys and the legends it covers
/// are cut out of it in paper, as strongly as it covers them; on the sun or moon (`eclipse`) a legend is cut out of it.
/// A turned key (a solved page's `key_turns`) turns its plates and rule and is drawn in z order; its legends, hint and
/// menu dot stay level where the turn takes them whatever `legend:` says, since a bit grid only stays whole level and
/// the cut-outs are on the screen's own grid.
pub(crate) fn emit_open_keys(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, near: &[meowpuut_glyph::DrawOp], eclipse: Option<&meowpuut_glyph::Eclipse>) {
    let r2 = region_start(enc);
    let (paper, ink, accent) = (pal.deck[0].color | 0xFF, pal.key_text, pal.accent);
    let px = |v: f32| (v * layout.scale).round() / layout.scale;
    let pixel = tm.font_family == 4;
    let mut cut: Vec<LegendMask> = Vec::new();
    let mut missing: Vec<(u32, f32, f32)> = Vec::new();
    let (mut gx0, mut gy0, mut gx1, mut gy1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for i in draw_order(layout) {
        let k = &layout.keys[i];
        let angle = layout.key_turns.get(i).map_or(0.0, |t| t.angle);
        let (ex, ey) = turned_reach(k, angle);
        gx0 = gx0.min(k.x - ex);
        gy0 = gy0.min(k.y - ey);
        gx1 = gx1.max(k.x + k.w + ex);
        gy1 = gy1.max(k.y + k.h + ey);
        let is_return = k.role == KeyRole::Accent || k.icon_id == 0x84 || legends::is_return_title(&k.label);
        let plate = tm.return_plate && is_return;
        let space = tm.space_rule && k.role == KeyRole::Space;
        let legend = if space {
            None
        } else if k.icon_id != 0 {
            legends::icon(k.icon_id)
        } else {
            legends::label(&k.label, is_return)
        };
        let pinyin = (!k.pinyin_hint.is_empty()).then(|| PinyinBands::of(k));
        let (cx, cy) = (k.x + k.w * 0.5, k.y + k.h * 0.5);
        // The legend's centre: the cap's, or above a Pinyin reading, where the turn takes it.
        let (lx, ly) = pinyin.as_ref().map_or((cx, cy), |p| turned_point((cx, cy), (cx, p.label_cy), angle));
        // The ink, not its halo, must fit the room (the key inset 2 pt; above a reading, its band): the halo may reach
        // into the gap.
        let (room_w, room_h) = (k.w - 4.0, pinyin.as_ref().map_or(k.h, |p| 2.0 * (p.label_cy - k.y)) - 4.0);
        let mut bit = tm.legend_bit;
        if let Some(lg) = &legend {
            while bit > 1.0 && (f32::from(lg.cols) * bit > room_w + 2.0 || f32::from(lg.rows) * bit > room_h) {
                bit -= 1.0;
            }
        }
        // A label the hand-cut table lacks, in the pixel type (Android `GlyphKeyPainter.label`).
        missing.clear();
        let type_size = match &pinyin {
            Some(p) => p.label_pt,
            None if k.label_pt > 0.0 => k.label_pt,
            None => (k.h * 0.36).min(16.0),
        };
        let label_bit = (legend.is_none() && !space && !k.label.is_empty() && pixel).then(|| type_bit(&k.label, type_size, k.w - 8.0, layout.scale));
        let typed = label_bit.and_then(|b| type_mask(&k.label, lx, ly, b, px, &mut missing));
        let plate_h = (k.h - 6.0).min(30.0);
        let plate_rect = if plate {
            let (w, h) = ((k.w - 18.0).max(24.0), (plate_h + 4.0).min(k.h - 2.0));
            Some([px(cx - w / 2.0), px(cy - h / 2.0), px(w), px(h)])
        } else {
            None
        };
        let geom = [cx, cy, k.w, k.h, cx / layout.view_w, cy / layout.view_h];
        let timing = [KEY_RELEASE_MS, if tm.press_style == 1 { 0.94 } else { 1.0 }, tm.sink_depth, tm.stiffness, tm.damping, tm.ripple, tm.tilt];
        // The plate a held key turns to (unseen at rest): round the legend, or along the space bar's rule.
        let held = if plate_rect.is_some() {
            None
        } else if space {
            let inset = (k.w * 0.16).min(30.0);
            let w = (k.w - 2.0 * inset + 18.0).min(k.w - 2.0);
            Some([px(cx - w / 2.0), px(cy - plate_h / 2.0), px(w), px(plate_h)])
        } else {
            let ink_w = match (&legend, &typed) {
                (Some(lg), _) => f32::from(lg.cols) * bit,
                (None, Some(t)) => (t.cols - 6) as f32 * t.bit,
                (None, None) => 20.0,
            };
            let w = (ink_w + 14.0).max(26.0).min(k.w - 2.0);
            Some([px(cx - w / 2.0), px(cy - plate_h / 2.0), px(w), px(plate_h)])
        };
        // Held: a paper rim 2 pt round the ink plate. Its own group, so the press turns its paper in, not to ink; no
        // particles or effect of its own (the key's group below carries them).
        if let Some([x, y, w, h]) = held {
            if enc.push() {
                if angle != 0.0 {
                    turn_about(enc, (cx, cy), angle);
                }
                enc.anim_key(0, i as u16, tm.press_style, 0, geom, timing, [with_alpha(paper, 0.0), paper, accent]);
                if k.dimmed {
                    enc.alpha(DIMMED_KEY_ALPHA);
                }
                enc.silhouette(x - 2.0, y - 2.0, w + 4.0, h + 4.0, 2.0, with_alpha(paper, 0.0), 0.0, 0.0, 0.0, ShapeKind::Stepped, 0);
                enc.pop();
            }
        }
        if !enc.push() {
            continue;
        }
        if angle != 0.0 {
            turn_about(enc, (cx, cy), angle);
        }
        // Held: the plate turns ink (an unseen ink plate at rest on the other keys).
        let rest = if plate { accent } else { with_alpha(ink, 0.0) };
        if enc.anim_key(anim_key_particle_flags(tm), i as u16, tm.press_style, tm.press_effect, geom, timing, [rest, ink, accent]) {
            emit_key_fx(enc, tm, layout, i);
        }
        if k.dimmed {
            enc.alpha(DIMMED_KEY_ALPHA);
        }
        emit_key_view(enc, tm, layout, i);
        if let Some([x, y, w, h]) = plate_rect {
            enc.silhouette(x - 2.0, y - 2.0, w + 4.0, h + 4.0, 2.0, paper, 0.0, 0.0, 0.0, ShapeKind::Stepped, 0);
            enc.silhouette(x, y, w, h, 2.0, accent, 0.0, 0.0, 0.0, ShapeKind::Stepped, 0);
        } else if let Some([x, y, w, h]) = held {
            enc.silhouette(x, y, w, h, 2.0, rest, 0.0, 0.0, 0.0, ShapeKind::Stepped, 0);
        }
        // The space bar has no legend: its rule turns with the key, drawn before the level legends.
        if space {
            let inset = (k.w * 0.16).min(30.0);
            let (x0, x1, yb) = (px(k.x + inset), px(k.x + k.w - inset), px(cy + 4.0));
            enc.rect(x0 - 3.0, yb - 9.0, x1 - x0 + 6.0, 14.0, paper, FillOpts::default());
            enc.rect(x0, yb, x1 - x0, 3.0, ink, FillOpts::default());
            enc.rect(x0, yb - 6.0, 3.0, 6.0, ink, FillOpts::default());
            enc.rect(x1 - 3.0, yb - 6.0, 3.0, 6.0, ink, FillOpts::default());
            // While a word is composed the space bar picks it: a second rule above.
            if !matches!(k.label.as_str(), "空格" | "space" | "") {
                enc.rect(x0 + 6.0, yb - 6.0, x1 - x0 - 12.0, 3.0, ink, FillOpts::default());
            }
        }
        // Back to the screen's own frame for what stays level: each piece at the point the turn takes it to.
        let upright = angle != 0.0 && enc.push();
        if upright {
            turn_about(enc, (cx, cy), -angle);
        }
        if let Some(lg) = legend {
            let (gw, gh) = (f32::from(lg.cols + 2) * bit, f32::from(lg.rows + 2) * bit);
            let (x, y) = (px(lx - gw / 2.0) + bit, px(ly - gh / 2.0) + bit);
            if plate {
                enc.pixel_bits(x, y, bit, paper, 0, lg.cols, lg.rows, 0, 0, &lg.bits);
            } else if eclipse.is_none() && near.is_empty() {
                enc.pixel_bits(x, y, bit, ink, paper, lg.cols, lg.rows, 1, 0, &lg.bits);
            } else {
                // Its bits as a mask only when something cuts it: the sun or moon, or what is near by day.
                let (cols, rows) = (usize::from(lg.cols), usize::from(lg.rows));
                let on = |i: usize| lg.bits[i / 8] & (0x80 >> (i % 8)) != 0;
                let mask = LegendMask::new(x - bit, y - bit, bit, cols + 2, rows + 2, (0..rows * cols).filter(|&i| on(i)).map(|i| (i / cols + 1, i % cols + 1)), false);
                match eclipse.filter(|e| mask.eclipsed(e)) {
                    Some(e) => mask.emit_haloed(enc, ink, paper, Some(e)),
                    None => {
                        enc.pixel_bits(x, y, bit, ink, paper, lg.cols, lg.rows, 1, 0, &lg.bits);
                    }
                }
                cut.push(mask);
            }
        } else if let Some(mask) = typed {
            mask.emit_haloed(enc, ink, paper, eclipse.filter(|e| mask.eclipsed(e)));
            cut.push(mask);
        } else if label_bit.is_none() && !space && !k.label.is_empty() {
            centred_text(enc, &k.label, lx, ly, if pinyin.is_some() { type_size } else { (k.h * 0.36).min(16.0) }, ink, 1, 2, tm.font_family, pixel);
        }
        if let Some(p) = &pinyin {
            let (hx, hy) = turned_point((cx, cy), (cx, p.hint_cy), angle);
            if pixel {
                // The pixel type, haloed in paper like every hint here, at whole device pixels a bit.
                let breathes = open_pinyin_breath(enc, layout, k, hx, hy);
                let hint_ink = pinyin_ink(layout, ink);
                let mut gaps = Vec::new();
                let sc = layout.scale.max(1.0);
                let b = (p.hint_pt / 12.0 * sc).round().max(sc.ceil()) / sc;
                if let Some(mask) = type_mask(&k.pinyin_hint, hx, hy, b, px, &mut gaps) {
                    mask.emit_haloed(enc, hint_ink, paper, eclipse.filter(|e| mask.eclipsed(e)));
                    cut.push(mask);
                }
                for &(cp, x, y) in &gaps {
                    emit_pixel_char(enc, cp, x, y, b, hint_ink, paper);
                }
                if breathes {
                    enc.pop();
                }
            } else {
                emit_pinyin_hint(enc, layout, k, hx, hy, p.hint_pt, ink, 0, false);
            }
        }
        if let Some(b) = label_bit {
            for &(cp, x, y) in &missing {
                emit_pixel_char(enc, cp, x, y, b, ink, paper);
            }
        }
        if !k.hint.is_empty() {
            let size = LEGEND_HINT_PT.min(k.h * 0.78);
            let side = (size + 2.0).ceil();
            let (hx, hy) = turned_point((cx, cy), (k.x + k.w - 1.0 - side * 0.5, k.y + 3.0 + side * 0.5), angle);
            if pixel {
                // A hint in the pixel type at its own size (whole device pixels a bit), its ink lighter, its halo whole
                // (Android `GlyphKeyPainter` 126-130 keeps the halo opaque under a light hint).
                missing.clear();
                let sc = layout.scale.max(1.0);
                let b = (size / 12.0 * sc).round().max(sc.ceil()) / sc;
                if let Some(mask) = type_mask(&k.hint, hx, hy, b, px, &mut missing) {
                    mask.emit_haloed(enc, scale_alpha(ink, 0.68), paper, eclipse.filter(|e| mask.eclipsed(e)));
                    cut.push(mask);
                }
                for &(cp, x, y) in &missing {
                    emit_pixel_char(enc, cp, x, y, b, scale_alpha(ink, 0.68), paper);
                }
            } else {
                centred_text(enc, &k.hint, hx, hy, size, scale_alpha(ink, 0.68), 1, 2, 0, false);
            }
        }
        if k.has_menu_dot {
            let (mx, my) = if angle == 0.0 {
                (k.x + k.w - 8.0, k.y + 5.0)
            } else {
                let (x, y) = turned_point((cx, cy), (k.x + k.w - 6.5, k.y + 6.5), angle);
                (x - 1.5, y - 1.5)
            };
            enc.rect(px(mx), px(my), 3.0, 3.0, pal.ink_sec, FillOpts::default());
        }
        if upright {
            enc.pop();
        }
        enc.pop();
    }
    if !near.is_empty() {
        let inks = SceneInks::of(pal, layout.dark);
        emit_glyph_ops(enc, near, &inks, layout);
        let near_right = near.iter().fold(0.0f32, |m, op| match *op {
            meowpuut_glyph::DrawOp::Rect { x, w, .. } => m.max((x + w) as f32),
            _ => m,
        });
        emit_glyph_seam(enc, tm.glyph_seam.1, layout, near_right);
        // The legends the near things cover, cut out of them in paper (no halo), as strongly as they cover them
        // (Android `NearCut`: the near art's alpha).
        for mask in &cut {
            let (mx1, my1) = (mask.x + mask.cols as f32 * mask.bit, mask.y + mask.rows as f32 * mask.bit);
            for op in near {
                let meowpuut_glyph::DrawOp::Rect { x, y, w, h, color } = *op else { continue };
                let a = color >> 24;
                let (nx0, ny0, nx1, ny1) = (x as f32, y as f32, (x + w) as f32, (y + h) as f32);
                if a == 0 || nx1 <= mask.x || nx0 >= mx1 || ny1 <= mask.y || ny0 >= my1 {
                    continue;
                }
                let tone = with_alpha(paper, a as f32 / 255.0);
                for r in 0..mask.rows {
                    for c in 0..mask.cols {
                        if !mask.ink[r * mask.cols + c] {
                            continue;
                        }
                        let (bx0, by0) = (mask.x + c as f32 * mask.bit, mask.y + r as f32 * mask.bit);
                        let (ix0, iy0, ix1, iy1) = (bx0.max(nx0), by0.max(ny0), (bx0 + mask.bit).min(nx1), (by0 + mask.bit).min(ny1));
                        if ix1 > ix0 && iy1 > iy0 {
                            enc.rect(ix0, iy0, ix1 - ix0, iy1 - iy0, tone, FillOpts::default());
                        }
                    }
                }
            }
        }
    }
    if !layout.keys.is_empty() {
        close_region(enc, 2, false, r2, [gx0 - 4.0, gy0 - 4.0, gx1 - gx0 + 8.0, gy1 - gy0 + 8.0]);
    }
}
