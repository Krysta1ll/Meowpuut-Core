//! Region 1, the candidate bar: its architecture, candidates and the chevron.

use super::*;

/// The bar is one of the four architectures (`emit_bar_architecture`, each an opaque or near-opaque plate) and not the
/// capsule glass; opaque and increased-contrast pages fall back to the capsule.
pub(crate) fn architecture_bar(tm: &ThemeModel, layout: &LayoutState) -> bool {
    tm.bar_style != "capsule" && !layout.opaque && !layout.high_contrast
}

/// The glass plate's outline; `None` when the bar draws no plate (an architecture bar, or `glass: flat`).
pub(crate) fn glass_shape(tm: &ThemeModel, layout: &LayoutState) -> Option<ShapeKind> {
    let architecture = architecture_bar(tm, layout);
    match glass_shape_name(tm, layout) {
        _ if architecture => None,
        _ if tm.material == "pixel" => Some(ShapeKind::Stepped),
        "wave" => Some(ShapeKind::Wave),
        "cloud" => Some(ShapeKind::Cloud),
        "flat" => None,
        _ => Some(ShapeKind::RRect),
    }
}

/// Whether the plate actually paints over what is behind it: a backdrop material always does, a tint only above
/// zero opacity. Where it does not, a cat "under the glass" is in plain view.
pub(crate) fn glass_covers(tm: &ThemeModel, layout: &LayoutState) -> bool {
    architecture_bar(tm, layout) || glass_shape(tm, layout).is_some() && (material_kind(&tm.material).is_some() || layout.opaque || tm.bar_opacity.map_or(true, |o| o > 0.0))
}

pub(crate) fn emit_candidate_bar(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, plates: &Plates) {
    let (bx, by, bw, bh) = (layout.bar_x, layout.bar_y, layout.bar_w, layout.bar_h);
    let r1 = region_start(enc);
    // Edge seating: 米米莫 sits under the glass (iOS draws him before it); what of him rises above the glass is drawn
    // with the cats in front (`emit_cats`), so a theme's `belowPopup` overlay lies under his head, not over it.
    let mut region = [bx, by - 2.0, bw, bh + 8.0];
    if edge_left_ok(tm, layout) {
        let cat = EdgeCats::of(tm, layout).left;
        let split = edge_left_split(layout);
        cat.emit_rows(enc, split, f64::INFINITY);
        record_edge_left(tm, layout, &cat);
        // The region holds the part drawn here: the canvas below the split.
        let [x, y, w, h] = cat.canvas();
        let top = y.max(split);
        let [x, y, w, h] = [x, top, w, y + h - top].map(|v| v as f32);
        let (x0, y0) = (region[0].min(x), region[1].min(y));
        region = [x0, y0, (region[0] + region[2]).max(x + w) - x0, (region[1] + region[3]).max(y + h) - y0];
    }
    let pixel_bar = tm.material == "pixel";
    let architecture = architecture_bar(tm, layout);
    if let Some(view) = plates.bar.as_deref().filter(|_| enc.push()) {
        enc.translate(bx, by);
        enc.append_list(view).expect("a view's list comes from our own encoder");
        enc.pop();
    }
    let shape = glass_shape(tm, layout).filter(|_| plates.bar.is_none());
    if let Some(shape) = shape {
        // `material: pixel` bars are pixel-art plates: 2 pt steps, ink rim.
        let param = if pixel_bar { 2.0 } else { bh * 0.5 };
        enc.shadow_drop(bx, by, bw, bh, param, 0.0, 1.0, 6.0, 0x0000_0014, shape, true);
        let bar_a = f32::from((pal.bar_bg & 0xFF) as u8) / 255.0;
        // iOS `barAlpha` for `material: glass`: soft 0.80, balanced 0.72, vivid 0.62. Balanced is the strength every
        // glass bar was drawn with, so it scales by 1 and the other two by their ratio to it.
        let glass_ratio = match (tm.material.as_str(), tm.glass_strength.as_str()) {
            ("glass", "soft") => 0.80 / 0.72,
            ("glass", "vivid") => 0.62 / 0.72,
            _ => 1.0,
        };
        let tint_a = (bar_a * tm.bar_opacity.unwrap_or(0.35 + 0.65 * tm.material_strength) * glass_ratio).min(1.0);
        let tint = with_alpha(pal.bar_bg, if layout.opaque { 1.0 } else { tint_a });
        match material_kind(&tm.material) {
            Some(kind) => {
                let strength = (tm.material_strength * 3.0).round().clamp(0.0, 3.0) as u8;
                let flags = strength | if layout.dark { 0x04 } else { 0 };
                enc.material_backdrop(bx, by, bw, bh, param, tint, kind, shape, 24, flags);
            }
            None => {
                enc.silhouette(bx, by, bw, bh, param, tint, 0.0, 0.0, 0.0, shape, 0);
            }
        }
        let rim = if pixel_bar { pal.key_border } else { scale_alpha(pal.pill_rim, 0.9) };
        // iOS draws no rim around a matte bar.
        let rim_w = if tm.material == "matte" { 0.0 } else { tm.bar_border.unwrap_or(1.0) };
        if rim_w > 0.0 {
            enc.silhouette(bx, by, bw, bh, param, rim, rim_w, 0.0, 0.0, shape, 2);
        }
    } else if architecture {
        emit_bar_architecture(enc, &tm.bar_style, pal, layout);
    }
    // MLY1's chevron when the page was solved; else the host's expand key; the default bar's place only with neither.
    let (chev_x, chev_y) = match (&layout.geometry, layout.chevron_at) {
        (Some(g), _) => (g.chevron.cx, g.chevron.cy),
        (None, Some(at)) => at,
        (None, None) => chevron_center(tm, layout),
    };
    chassis_assets::emit_bar_ends(enc, tm, layout, chev_x);
    // The host's row ends where its expand key (34 pt on a 46 pt bar) begins and scrolls under that end: the cell that runs
    // past it is cut there, not drawn under the chevron. A solved page lays its own cells clear of its chevron.
    let row_end = match (&layout.geometry, layout.chevron_at) {
        (None, Some((x, _))) => Some(x - 17.0 * bh / 46.0),
        _ => None,
    };
    emit_words(enc, tm, pal, layout, plates, row_end, None);
    // MLY1's chevron was resolved above so `emit_bar_ends` could measure the trailing span.
    if let Some(view) = plates.chevron.as_deref() {
        if layout.chevron_enabled && enc.push() {
            enc.translate(chev_x, chev_y);
            enc.append_list(view).expect("a view's list comes from our own encoder");
            enc.pop();
        }
    } else {
        emit_chevron(enc, tm, pal, layout, chev_x, chev_y);
    }
    close_region(enc, 1, false, r1, region);
}

/// The row of words in the bar, or with `panel` the words lying in it, cut at its edge.
fn emit_words(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, plates: &Plates, row_end: Option<f32>, panel: Option<&KeyMetric>) {
    let (by, bh) = (layout.bar_y, layout.bar_h);
    let plate = if panel.is_some() { &plates.panel_pill } else { &plates.pill };
    let idle = !has_active_candidates(layout);
    let here = |c: &CandidateItem| in_panel(layout, c) == panel.is_some();
    // The chosen word's own plate lies under every word and does not fade with them.
    let plated = layout.candidates.iter().find(|c| c.selected && here(c)).is_some_and(|c| {
        let away = panel.is_some() && open_word(enc, tm, layout, c, |l| LayerPose { alpha: (1.0, 0.0), ..l });
        let plated = !layout.high_contrast && emit_plate(enc, tm, plate.as_deref(), c, panel.is_none() && tm.touch.legend.cells.is_none());
        if away {
            enc.pop();
        }
        plated
    });
    let fading = panel.is_none() && open_words(enc, tm, layout);
    for (i, c) in layout.candidates.iter().enumerate().filter(|(_, c)| here(c)) {
        let (cx, cy) = (c.x + c.w * 0.5, c.y + c.h * 0.5);
        // iOS candidate text: the host's size (else 20 pt), capped at 79 % of the pill so a short pinned cell holds it;
        // medium when selected and in the idle row.
        let size = candidate_label_size(layout.candidate_label_pt.get(i).copied(), c.h) * tm.candidate_scale;
        // A cell on an arc turns with the tangent; the pill and its text turn together about the cell's centre.
        let turn = layout.candidate_angle.get(i).copied().filter(|a| a.abs() > 1e-4);
        // Every step is its own statement: a refused one must not skip the `pop` that closes the `push`.
        let turned = turn.is_some() && enc.push();
        if let (true, Some(a)) = (turned, turn) {
            enc.translate(cx, cy);
            enc.rotate(a);
            enc.translate(-cx, -cy);
        }
        let cut = row_end.filter(|end| !turned && c.x < *end && c.x + c.w > *end).filter(|_| enc.push());
        if let Some(end) = cut {
            enc.clip(0.0, by, end, bh);
        }
        if let Some(cells) = tm.touch.legend.cells.as_ref().filter(|_| !c.selected && !c.secondary) {
            let after_plain = i > 0 && !layout.candidates[i - 1].selected;
            if panel.is_some_and(|p| p.h > p.w) {
                // A panel higher than it is wide is a list of readings, one under the other.
                if after_plain {
                    cells.rule(enc, c, layout.dark);
                }
            } else if idle || panel.is_some() {
                cells.chip(enc, c, layout.dark);
            } else if after_plain {
                cells.dots(enc, c, layout.dark);
            }
        }
        let ink = if c.selected {
            // Increased contrast: the pill is the theme's own tone darkened until white text on it reads (B-07), flat.
            let (top, bot, text) = if layout.high_contrast {
                let flat = contrast_pill(pal.pill_bot, pal.accent);
                (flat, flat, WHITE)
            } else {
                (pal.pill_top, pal.pill_bot, pal.pill_text)
            };
            let stops = [GradStop { color: top, t: 0.0 }, GradStop { color: bot, t: 1.0 }];
            if !plated {
                enc.grad_linear(c.x, c.y, c.w, c.h, c.h * 0.5, (cx, c.y), (cx, c.y + c.h), ShapeKind::RRect, 0.0, &stops);
            }
            text
        } else if c.secondary {
            pal.ink_sec
        } else if idle {
            // Quick marks: `CandidateInk.text` at 80 %, unless the theme sets the words itself.
            scale_alpha(pal.ink, if tm.touch.legend.base.is_some() || tm.touch.legend.cells.is_some() { 1.0 } else { 0.8 })
        } else {
            pal.ink
        };
        let base_w = tm.font_weight.unwrap_or(1);
        let cand_w = if c.selected || idle { tm.font_weight.map_or(2, |w| (w + 1).min(3)) } else { base_w };
        let cand_family = if tm.font_family <= 3 { tm.font_family } else { 0 };
        let sunk = panel.is_some() && open_word(enc, tm, layout, c, |l| LayerPose { shift: tm.touch.legend.sink, ..l });
        let key = if panel.is_some() { word_key(layout, c) } else { None };
        let down = key.and_then(|i| Some((i, tm.touch.legend.pressed(&layout.keys[i], layout.dark)?)));
        for (ink, alpha) in [(Some(ink), (1.0, 0.0)), (down.map(|d| d.1), (0.0, 1.0))] {
            let Some(ink) = ink else { break };
            let toned = down.is_some_and(|(i, _)| open_tone(enc, i, alpha));
            // The letters sit on the theme's own baseline here too; nothing is cut into the bar under them.
            if let Some(cells) = &tm.touch.legend.cells {
                cells.word(enc, c, ink, layout.scale, row_end.unwrap_or(f32::INFINITY));
            } else if let Some((all, _)) = tm.touch.legend.base {
                let weight = tm.touch.accent_weight.filter(|_| c.selected).unwrap_or(base_w);
                enc.text(&c.text, cx, cy + size * all, size, ink, 1, 0, weight, cand_family, false);
            } else {
                themed_text(enc, tm, Role::Candidate, &c.text, cx, cy, size, ink, 1, cand_w, cand_family, false);
            }
            if toned {
                enc.pop();
            }
        }
        if sunk {
            enc.pop();
        }
        if turned || cut.is_some() {
            enc.pop();
        }
    }
    if fading {
        enc.pop();
    }
}

/// The box words lie in: the expanded page's, or the nine keys' column of readings.
fn panel_of(layout: &LayoutState) -> Option<&KeyMetric> {
    layout.keys.iter().find(|k| k.role == KeyRole::Panel)
}

/// Whether a word lies in the panel rather than in the bar's row.
pub(crate) fn in_panel(layout: &LayoutState, c: &CandidateItem) -> bool {
    c.y + c.h * 0.5 > layout.bar_y + layout.bar_h && panel_of(layout).is_some()
}

/// The words of the panel, over the keys.
pub(crate) fn emit_panel_words(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, plates: &Plates) {
    let Some(k) = panel_of(layout).filter(|_| enc.push()) else { return };
    enc.clip(k.x, k.y, k.w, k.h);
    emit_words(enc, tm, pal, layout, plates, None, Some(k));
    enc.pop();
}

/// iOS `UgcCandidateBarArchitecture` (`platen`, `lcd`, `scroll`, `liquidIsland`) in the glass frame;
/// SwiftUI `.opacity` multiplies a colour's own alpha (`scale_alpha`).
pub(crate) fn emit_bar_architecture(enc: &mut Encoder, style: &str, pal: &TonePalette, layout: &LayoutState) {
    let (bx, by, bw, bh, dark) = (layout.bar_x, layout.bar_y, layout.bar_w, layout.bar_h, layout.dark);
    let pick = |d: f32, l: f32| if dark { d } else { l };
    let solid = FillOpts::default();
    match style {
        "platen" => {
            enc.shadow_drop(bx, by, bw, bh, 6.0, 0.0, 2.0, 3.0, with_alpha(BLACK, 0.45), ShapeKind::RRect, true);
            let roller = [
                GradStop { color: 0x2C2C_32FF, t: 0.0 },
                GradStop { color: pal.bar_bg, t: 0.5 },
                GradStop { color: 0x0C0C_0FFF, t: 1.0 },
            ];
            let cx = bx + bw * 0.5;
            enc.grad_linear(bx, by, bw, bh, 6.0, (cx, by), (cx, by + bh), ShapeKind::RRect, 0.0, &roller);
            // The 0.8 pt top highlight, cut by the plate's 6 pt corners at its mid-height.
            let cut = 6.0 - (36.0f32 - (6.0f32 - 0.4).powi(2)).sqrt();
            enc.rect(bx + cut, by, bw - 2.0 * cut, 0.8, with_alpha(WHITE, 0.16), solid);
            // Paper-bail ruler: a tick every 11 pt from 12 pt in, every fifth one long.
            let mut x = 12.0;
            let mut i = 0u32;
            while x < bw - 12.0 {
                let (len, a) = if i.is_multiple_of(5) { (4.5, 0.45) } else { (2.5, 0.22) };
                enc.line(bx + x, by + bh - 1.5 - len, bx + x, by + bh - 1.5, 0.8, scale_alpha(pal.key_border, a));
                x += 11.0;
                i += 1;
            }
            enc.silhouette(bx, by, bw, bh, 6.0, scale_alpha(pal.key_border, 0.32), 0.9, 0.0, 0.0, ShapeKind::RRect, 2);
        }
        "lcd" => {
            enc.silhouette(bx, by, bw, bh, 5.0, scale_alpha(pal.bar_bg, 0.96), 0.0, 0.0, 0.0, ShapeKind::RRect, 0);
            let dot = scale_alpha(pal.ink, pick(0.08, 0.06));
            let mut y = 3.0;
            while y < bh {
                let mut x = 3.0;
                while x < bw {
                    enc.rect(bx + x, by + y, 1.1, 1.1, dot, solid);
                    x += 4.0;
                }
                y += 4.0;
            }
            enc.silhouette(bx, by, bw, bh, 5.0, with_alpha(BLACK, pick(0.72, 0.25)), 1.6, 0.0, 0.0, ShapeKind::RRect, 2);
            // `RoundedRectangle(cornerRadius: 4).inset(by: 1.4)`: the inset shrinks the corner too.
            let accent = scale_alpha(pal.accent, 0.38);
            enc.silhouette(bx + 1.4, by + 1.4, bw - 2.8, bh - 2.8, 2.6, accent, 0.65, 0.0, 0.0, ShapeKind::RRect, 2);
        }
        "scroll" => {
            let shadow = with_alpha(BLACK, pick(0.35, 0.12));
            let (px, pw) = (bx + 6.0, bw - 12.0);
            // Rods: 7 x 38 pt capsules centred in an 8 pt column at each end, brass caps at both ends.
            let ry = by + (bh - 38.0) * 0.5;
            let rods = [bx, bx + bw - 8.0];
            enc.shadow_drop(px, by, pw, bh, 4.0, 0.0, 1.5, 3.0, shadow, ShapeKind::RRect, true);
            for col in rods {
                enc.shadow_drop(col + 0.5, ry, 7.0, 38.0, 3.5, 0.0, 1.5, 3.0, shadow, ShapeKind::RRect, false);
            }
            enc.silhouette(px, by, pw, bh, 4.0, scale_alpha(pal.bar_bg, 0.95), 0.0, 0.0, 0.0, ShapeKind::RRect, 0);
            enc.silhouette(px, by, pw, bh, 4.0, scale_alpha(pal.key_border, 0.55), 0.75, 0.0, 0.0, ShapeKind::RRect, 2);
            let wood = [
                GradStop { color: pal.key_border, t: 0.0 },
                GradStop { color: 0x4D3B_2CFF, t: 0.5 },
                GradStop { color: 0x261C_14FF, t: 1.0 },
            ];
            for col in rods {
                let rx = col + 0.5;
                enc.grad_linear(rx, ry, 7.0, 38.0, 3.5, (rx, ry + 19.0), (rx + 7.0, ry + 19.0), ShapeKind::RRect, 0.0, &wood);
                for cap_y in [ry, ry + 35.0] {
                    enc.silhouette(col, cap_y, 8.0, 3.0, 1.5, 0xC9A9_6EFF, 0.0, 0.0, 0.0, ShapeKind::RRect, 0);
                }
            }
        }
        "liquidIsland" => {
            let r = bh * 0.5;
            enc.shadow_drop(bx, by, bw, bh, r, 0.0, 3.0, 6.0, with_alpha(BLACK, pick(0.45, 0.12)), ShapeKind::RRect, true);
            enc.silhouette(bx, by, bw, bh, r, scale_alpha(pal.bar_bg, 0.86), 0.0, 0.0, 0.0, ShapeKind::RRect, 0);
            let cx = bx + bw * 0.5;
            let sheen = [
                GradStop { color: with_alpha(WHITE, pick(0.14, 0.58)), t: 0.0 },
                GradStop { color: CLEAR, t: 0.5 },
                GradStop { color: with_alpha(BLACK, pick(0.22, 0.05)), t: 1.0 },
            ];
            enc.grad_linear(bx, by, bw, bh, r, (cx, by), (cx, by + bh), ShapeKind::RRect, 0.0, &sheen);
            let rim = [
                GradStop { color: with_alpha(WHITE, pick(0.34, 0.85)), t: 0.0 },
                GradStop { color: scale_alpha(pal.key_border, 0.48), t: 0.5 },
                GradStop { color: with_alpha(WHITE, pick(0.12, 0.35)), t: 1.0 },
            ];
            enc.grad_linear(bx, by, bw, bh, r, (bx, by), (bx + bw, by + bh), ShapeKind::RRect, 0.9, &rim);
        }
        other => unreachable!("barStyle `{other}` passed the parser's list"),
    }
}

/// iOS `CandidateRegionLayout.chevron`: with cats on the bar the expand key is tucked under 莫莫's
/// chin (2 pt left of the outline below the cheek, centred on the candidates' band, 2 pt low);
/// without cats it keeps to the bar's trailing end.
pub(crate) fn chevron_center(tm: &ThemeModel, layout: &LayoutState) -> (f32, f32) {
    const GLYPH_W: f64 = 17.5;
    const GLYPH_H: f64 = 10.5;
    if tm.cat_seating == "hidden" {
        return (layout.bar_x + layout.bar_w - 24.0, layout.bar_y + layout.bar_h * 0.5 + 1.2);
    }
    let (top, gh) = (f64::from(layout.bar_y), f64::from(layout.bar_h));
    let s = gh / 46.0;
    let rim_y = CatEdge::of(tm, layout).band_top() * gh;
    let [rx, ry, rw, rh] = EdgeCats::of(tm, layout).right.frame;
    let cy = top + gh * 0.5 + rim_y * 0.5 + 2.0 * s;
    let glyph_top = (cy - GLYPH_H * 0.5 - ry) / rh;
    let chin = rx + rw * (glyph_top - 0.66).max(0.0);
    ((chin - 2.0 * s - GLYPH_W * 0.5) as f32, cy as f32)
}

/// The bar's chevron (iOS `CandidateRegionView.chevron`): 字景 cuts it by hand (`GlyphBits.chevron`, 2 pt
/// bits, ink with a one-bit halo of paper, 35 % when it cannot act); every other skin draws the system
/// chevron in the candidate ink at 85 % (25 % when it cannot act).
pub(crate) fn emit_chevron(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState, cx: f32, cy: f32) {
    if tm.material == "glyph" && !layout.high_contrast {
        const CHEVRON: [&str; 4] = ["XX...XX", ".XX.XX.", "..XXX..", "...X..."];
        const BIT: f32 = 2.0;
        let mut bits = [0u8; 4];
        for (r, row) in CHEVRON.iter().enumerate() {
            for (c, ch) in row.bytes().enumerate() {
                if ch == b'X' {
                    let i = r * 7 + c;
                    bits[i / 8] |= 0x80 >> (i % 8);
                }
            }
        }
        let a = if layout.chevron_enabled { 1.0 } else { 0.35 };
        let (ink, halo) = (scale_alpha(pal.ink, a), scale_alpha(pal.deck[0].color | 0xFF, a));
        enc.pixel_bits(cx - 3.5 * BIT, cy - 2.0 * BIT, BIT, ink, halo, 7, 4, 1, 0, &bits);
    } else if let Some(width) = tm.touch.chevron {
        let opts = PathExOpts { stroke_width: width, cap: PATH_CAP_ROUND, join: PATH_JOIN_ROUND, ..PathExOpts::default() };
        // A drawn line has no dimmed look: with nothing to open there is no chevron.
        if !layout.chevron_enabled {
            return;
        }
        // It points where the page of words will go: down to open, up to close.
        // The page has tabs; a column of readings beside the keys has none.
        let open = layout.keys.iter().any(|k| matches!(k.role, KeyRole::Tab | KeyRole::TabOn));
        let s = if open { -3.0 } else { 3.0 };
        enc.path_ex(pal.ink_sec, opts, &[PATH_VERB_MOVE, PATH_VERB_LINE, PATH_VERB_LINE], &[(cx - 6.0, cy - s), (cx, cy + s), (cx + 6.0, cy - s)]);
    } else {
        let a = if layout.chevron_enabled { 0.85 } else { 0.25 };
        enc.icon(0x87, 0, cx, cy, 29.0, scale_alpha(pal.ink, a));
    }
}

/// WCAG 2.x relative luminance of an `RRGGBBAA` colour.
fn luminance(rgba: u32) -> f64 {
    let ch = |shift: u32| {
        let c = f64::from((rgba >> shift) & 0xFF) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(24) + 0.7152 * ch(16) + 0.0722 * ch(8)
}

fn contrast_with_white(rgba: u32) -> f64 {
    1.05 / (luminance(rgba) + 0.05)
}

/// The increased-contrast selected-candidate pill (B-07; the install used to store it as `palette.*.contrastPill`,
/// always derived, so the model carries none): the darker of the pill's bottom colour and the accent, darkened
/// proportionally until white on it reaches 4.5:1. Same arithmetic as `meowpuut_skin::ugc_schema::derive_contrast_pill`.
pub(crate) fn contrast_pill(pill_bot: u32, accent: u32) -> u32 {
    let base = if luminance(pill_bot) <= luminance(accent) { pill_bot } else { accent };
    let scaled = |s: f64| -> u32 {
        let ch = |shift: u32| (f64::from((base >> shift) & 0xFF) * s).floor().clamp(0.0, 255.0) as u32;
        (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | 0xFF
    };
    let solid = (base & 0xFFFF_FF00) | 0xFF;
    if contrast_with_white(solid) >= 4.5 {
        return solid;
    }
    let (mut lo, mut hi, mut best) = (0.0f64, 1.0f64, scaled(0.0));
    for _ in 0..16 {
        let mid = (lo + hi) * 0.5;
        let cand = scaled(mid);
        if contrast_with_white(cand) >= 4.5 {
            best = cand;
            lo = mid;
        } else {
            hi = mid;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::contrast_pill;

    #[test]
    fn the_contrast_pill_is_the_one_the_install_derives() {
        let tones: Vec<u32> = (0..=255u32).step_by(51).flat_map(|r| (0..=255u32).step_by(85).flat_map(move |g| (0..=255u32).step_by(51).map(move |b| (r << 24) | (g << 16) | (b << 8) | 0xFF))).collect();
        for &pill in &tones {
            for &accent in tones.iter().step_by(7) {
                let rgb = |c: u32| [(c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8];
                let got = contrast_pill(pill, accent);
                let want = meowpuut_skin::ugc_schema::derive_contrast_pill(rgb(pill), rgb(accent));
                assert_eq!(format!("#{:02X}{:02X}{:02X}", got >> 24, (got >> 16) & 0xFF, (got >> 8) & 0xFF), want, "pill {pill:08X} accent {accent:08X}");
            }
        }
    }
}

/// A candidate's text size before the theme's `candidate_scale`: the host's `label_pt` when it sent one, else 20 pt,
/// never above 79 % of the cell's height.
fn candidate_label_size(label_pt: Option<f32>, cell_h: f32) -> f32 {
    label_pt.filter(|&pt| pt > 0.0).unwrap_or(20.0).min(cell_h * 0.79)
}

#[cfg(test)]
mod label_size_tests {
    use super::candidate_label_size;

    #[test]
    fn the_host_size_stays_inside_its_cell() {
        // No size from the host: 20 pt within 79 % (as before label_pt).
        assert_eq!(candidate_label_size(None, 32.0), 20.0);
        assert_eq!(candidate_label_size(Some(0.0), 22.0), 22.0 * 0.79);
        // 最小 on a 32 pt pill, and 較大 on a short pinned first cell (22 pt high): capped.
        assert_eq!(candidate_label_size(Some(14.0), 32.0), 14.0);
        assert_eq!(candidate_label_size(Some(24.0), 22.0), 22.0 * 0.79);
    }
}
