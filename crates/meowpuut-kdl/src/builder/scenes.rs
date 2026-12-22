//! `effects { scene: … }` (plan C7b): the 6 living scenes lowered from iOS `UgcLivingScenes`
//! (`iOS/App/UgcLivingScenes.swift`) into MDL1 deck ops.

use super::ugc::{parse_hex, parse_strength, Words};
use super::*;

pub(crate) const SCENE_KINDS: [&str; 7] = [
    "none",
    "typewriterRig",
    "clockwork",
    "inkWash",
    "waterPond",
    "constellation",
    "snowfall",
];

/// `effects { scene: <kind> [<I>x] [react <R>x] [#L [/ #D]] }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Scene {
    /// Index into [`SCENE_KINDS`] (`1..=6`; `0 = none` stores `None`).
    pub kind: u8,
    pub intensity: f32,
    pub reactivity: f32,
    pub color: Option<(u32, u32)>,
}

impl Scene {
    pub(crate) fn writes_v3(&self) -> bool {
        // `typewriterRig` (1) `near` rods and `aim` hammer; `inkWash` (3) and `waterPond` (4) `TIMELINE`s; `snowfall` (6)
        // `ANIM_AMBIENT(kind=7 scroll)` + `EMITTER`.
        matches!(self.kind, 1 | 3 | 4 | 6)
    }

    pub(crate) fn is_live(&self) -> bool {
        // `clockwork` (2), `waterPond` (4), `constellation` (5), `snowfall` (6) animate on the clock; `typewriterRig` (1)
        // and `inkWash` (3) answer the keys.
        matches!(self.kind, 1..=6)
    }
}

pub(crate) fn scene_writes_v3(tm: &ThemeModel) -> bool {
    !tm.v2_snapshot && tm.scene.as_ref().is_some_and(Scene::writes_v3)
}

pub(crate) fn scene_live(tm: &ThemeModel) -> bool {
    tm.scene.as_ref().is_some_and(Scene::is_live)
}

pub(crate) fn parse_scene(w: &mut Words<'_>) -> Result<Option<Scene>, LineProblem> {
    let kind_name = w.pick("scene", &SCENE_KINDS)?;
    let kind = SCENE_KINDS.iter().position(|k| *k == kind_name).unwrap_or(0) as u8;
    let mut intensity = 1.0f32;
    let mut reactivity = 1.0f32;
    let mut color = None;
    while let Some(tok) = w.next() {
        if tok == "react" || tok == "reactivity" {
            let v = w.value("react")?;
            reactivity = parse_strength(v).ok_or_else(|| LineProblem::UnknownValue(v.into()))?.clamp(0.0, 1.5);
        } else if let Some(l) = parse_hex(tok).filter(|_| tok.starts_with('#')) {
            let d = w.opt_slash_hex()?.unwrap_or(l);
            color = Some((l, d));
        } else {
            intensity = parse_strength(tok).ok_or_else(|| LineProblem::UnknownValue(tok.into()))?.clamp(0.2, 1.5);
        }
    }
    if kind == 0 {
        return Ok(None);
    }
    Ok(Some(Scene { kind, intensity, reactivity, color }))
}

impl ThemeModel {
    pub(crate) fn apply_scene(&mut self, w: &mut Words<'_>, later: &mut Vec<&'static str>) -> Result<(), LineProblem> {
        let parsed = parse_scene(w)?;
        if let Some(sc) = &parsed {
            if let Some(theme_keys::Kdl::Later(why)) = theme_keys::scene_kdl(SCENE_KINDS[sc.kind as usize]) {
                later.push(why);
            }
        }
        self.scene = parsed;
        Ok(())
    }
}

/// Emits the active living scene onto the deck (Region 0). Returns true when animated ops were emitted.
pub(crate) fn emit_scene(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState) -> bool {
    let Some(sc) = &tm.scene else {
        return false;
    };
    let col = sc.color.map_or(pal.accent, |(l, d)| if layout.dark { d } else { l });
    let still = tm.v2_snapshot || scene_still(layout);
    let inten = sc.intensity.clamp(0.2, 1.5);
    let react = sc.reactivity.clamp(0.0, 1.5);
    let (w, h) = (layout.view_w, layout.view_h);
    let min_dim = w.min(h);
    match sc.kind {
        1 => emit_typewriter_rig(enc, w, h, col, inten, still || layout.sensitive),
        2 => emit_clockwork(enc, w, h, min_dim, col, inten, react, still),
        3 => emit_ink_wash(enc, w, h, col, inten, still || layout.sensitive),
        4 => emit_water_pond(enc, w, h, col, inten, still, layout.sensitive),
        5 => emit_constellation(enc, w, h, min_dim, col, inten, still),
        6 => emit_snowfall(enc, w, h, col, inten, react, layout.sensitive, still),
        _ => false,
    }
}

/// A bloom or ripple that grows where the newest key went down: `TIMELINE` (trigger any key, origin 3) over `body`.
/// It stays invisible for its first 200 ms, so a burst of typing that restarts it every few tens of ms shows nothing
/// and the flicker gate's restart test sees a flat track; a pause lets it open (scale up, alpha up and back down).
/// Returns whether the `TIMELINE` was written. `still` (reduce motion, a sensitive field): nothing is drawn.
fn hit_bloom(enc: &mut Encoder, still: bool, to_scale: Option<f32>, body: impl FnOnce(&mut Encoder)) -> bool {
    if still || !enc.push() {
        return false;
    }
    let alpha = [(0.0f32, 0.0f32.to_bits(), 0u8), (200.0, 0.0f32.to_bits(), 0), (400.0, 1.0f32.to_bits(), 0), (900.0, 0.0f32.to_bits(), 0)];
    // Every track costs the flicker gate its flashes (a growth is half a flash on each of `sx` and `sy`), and a theme
    // may spend 3: a scene that also runs another timeline fades only (`to_scale = None`).
    let wrote = match to_scale {
        Some(to) => {
            let sc = [(0.0f32, 0.15f32.to_bits(), 0u8), (200.0, 0.15f32.to_bits(), 0), (900.0, to.to_bits(), 0)];
            enc.timeline_at(3, 2, 900.0, &[(3, &sc), (4, &sc), (5, &alpha)])
        }
        None => enc.timeline_at(3, 2, 900.0, &[(5, &alpha)]),
    };
    if wrote {
        body(enc);
    }
    enc.pop();
    wrote
}

fn emit_typewriter_rig(enc: &mut Encoder, w: f32, h: f32, col: u32, inten: f32, still: bool) -> bool {
    let top_y = h * 0.245;
    let bot_y = h * 0.96;
    let n = 17usize;
    let mut wrote = false;
    for i in 0..n {
        let frac = i as f32 / (n - 1) as f32;
        let bx = w * (0.055 + frac * 0.89);
        let top_x = w * 0.5 + (bx - w * 0.5) * 0.90;
        // A bar near the newest key lifts: `near` shortens it toward its eyelet by up to 20 % (1.0 -> 0.8, smoothed over
        // 200 ms, which keeps the swing under the flicker gate's step).
        let lift = !still && enc.push();
        if lift {
            wrote |= enc.anim_ambient(14, 0, [bx, top_y, 1.0, 0.8, 200.0, 4.0]);
        }
        enc.line(top_x, top_y, bx, bot_y, 4.4, with_alpha(BLACK, 0.62));
        enc.line(top_x, top_y, bx, bot_y, 2.0, with_alpha(col, (0.42 * inten).min(0.85)));
        enc.line(top_x, top_y, bx, bot_y, 0.8, with_alpha(WHITE, (0.16 * inten).min(0.45)));
        if lift {
            enc.pop();
        }
        let eye_r = 2.6f32;
        enc.circle(top_x, top_y, eye_r, with_alpha(BLACK, 0.82), FillOpts::default());
        enc.circle(top_x, top_y, eye_r, with_alpha(col, (0.58 * inten).min(0.95)), FillOpts { outline_width: Some(0.9), ..FillOpts::default() });
    }
    // The hammer arm lies along the bed and swings to the newest key (`aim`, `lastHit`); a field that must not show
    // where keys go down (and reduce motion) keeps it flat.
    let (px, py) = (w * 0.5, bot_y);
    let arm = !still && enc.push();
    if arm {
        wrote |= enc.anim_ambient(12, 7, [px, py, 0.0, 1.0, 0.0, 1.0]);
    }
    enc.line(px, py, px + w * 0.26, py, 2.6, with_alpha(BLACK, 0.62));
    enc.line(px, py, px + w * 0.26, py, 1.3, with_alpha(col, (0.5 * inten).min(0.9)));
    enc.circle(px + w * 0.26, py, 3.4, with_alpha(col, (0.6 * inten).min(0.95)), FillOpts::default());
    if arm {
        enc.pop();
    }
    enc.circle(px, py, 3.0, with_alpha(BLACK, 0.82), FillOpts::default());
    wrote
}

#[allow(clippy::too_many_arguments)]
fn emit_clockwork(enc: &mut Encoder, w: f32, h: f32, min_dim: f32, col: u32, inten: f32, react: f32, still: bool) -> bool {
    for ring in 0..3 {
        let rr = min_dim * (0.28 + ring as f32 * 0.16);
        enc.circle(w * 0.5, h * 0.54, rr, with_alpha(col, 0.08 * inten), FillOpts { outline_width: Some(0.7), ..FillOpts::default() });
    }
    let gears = [
        (w * 0.20, h * 0.56, min_dim * 0.30, 24usize, 1.0f32, 0.24f32),
        (w * 0.45, h * 0.46, min_dim * 0.18, 16, -1.5, 0.28),
        (w * 0.78, h * 0.64, min_dim * 0.33, 28, 0.85, 0.22),
        (w * 0.62, h * 0.30, min_dim * 0.14, 14, -1.8, 0.22),
    ];
    let mut wrote = false;
    let tau = core::f32::consts::TAU;
    for (cx, cy, r, teeth, dir, alpha) in gears {
        let op = alpha * inten;
        let open = !still && enc.push();
        if open {
            // `tapCount` signal is `tap_count * 0.25`: `0.88 * 0.25 = 0.22`, matching iOS `UgcLivingScenes`.
            wrote |= enc.anim_ambient(4, 1, [cx, cy, 0.26 * dir, 1.0, 0.0, 0.88 * react * dir]);
        }
        let outer_r = r;
        let root_r = r * 0.87;
        let step = tau / teeth as f32;
        let mut verbs = Vec::with_capacity(teeth * 4 + 1);
        let mut pts = Vec::with_capacity(teeth * 4);
        for i in 0..teeth {
            let a0 = i as f32 * step;
            let a1 = a0 + step * 0.22;
            let a2 = a0 + step * 0.50;
            let a3 = a0 + step * 0.72;
            verbs.push(if i == 0 { PATH_VERB_MOVE } else { PATH_VERB_LINE });
            pts.push((cx + a0.cos() * root_r, cy + a0.sin() * root_r));
            verbs.push(PATH_VERB_LINE);
            pts.push((cx + a1.cos() * outer_r, cy + a1.sin() * outer_r));
            verbs.push(PATH_VERB_LINE);
            pts.push((cx + a2.cos() * outer_r, cy + a2.sin() * outer_r));
            verbs.push(PATH_VERB_LINE);
            pts.push((cx + a3.cos() * root_r, cy + a3.sin() * root_r));
        }
        verbs.push(PATH_VERB_CLOSE);
        let shadow_opts = PathExOpts { stroke_width: 2.2, cap: PATH_CAP_ROUND, join: PATH_JOIN_ROUND, ..PathExOpts::default() };
        enc.path_ex(with_alpha(BLACK, op * 0.9), shadow_opts, &verbs, &pts);
        let metal_opts = PathExOpts { stroke_width: 1.05, cap: PATH_CAP_ROUND, join: PATH_JOIN_ROUND, ..PathExOpts::default() };
        enc.path_ex(with_alpha(col, op * 1.15), metal_opts, &verbs, &pts);

        let inner_r = r * 0.72;
        let hub_r = r * 0.20;
        enc.circle(cx, cy, inner_r, with_alpha(col, op * 0.85), FillOpts { outline_width: Some(1.1), ..FillOpts::default() });
        for s in 0..5 {
            let sa = s as f32 * (tau / 5.0);
            let (ca, sa_sin) = (sa.cos(), sa.sin());
            enc.line(cx + ca * hub_r, cy + sa_sin * hub_r, cx + ca * inner_r, cy + sa_sin * inner_r, 1.4, with_alpha(col, op * 0.9));
        }
        enc.circle(cx, cy, 3.0, with_alpha(0x9E2B_3CFF, (op * 1.9).min(0.95)), FillOpts::default());
        enc.circle(cx, cy, hub_r, with_alpha(col, op * 1.2), FillOpts { outline_width: Some(1.0), ..FillOpts::default() });
        if open {
            enc.pop();
        }
    }
    wrote
}

fn emit_ink_wash(enc: &mut Encoder, w: f32, h: f32, col: u32, inten: f32, still: bool) -> bool {
    let pi = core::f32::consts::PI;
    let mut verbs = vec![PATH_VERB_MOVE];
    let mut pts = vec![(0.0, h)];
    for i in 0..=32 {
        let u = i as f32 / 32.0;
        let y = h * 0.78 - ((u * pi * 1.6 + 0.4).sin() * 16.0 + (u * pi * 3.1).cos() * 7.0);
        verbs.push(PATH_VERB_LINE);
        pts.push((u * w, y));
    }
    verbs.push(PATH_VERB_LINE);
    pts.push((w, h));
    verbs.push(PATH_VERB_CLOSE);
    enc.path_ex(with_alpha(col, 0.14 * inten), PathExOpts::default(), &verbs, &pts);

    let mut mist_verbs = vec![PATH_VERB_MOVE];
    let mut mist_pts = vec![(0.0, h)];
    for i in 0..=24 {
        let u = i as f32 / 24.0;
        let y = h * 0.84 - ((u * pi * 1.3 + 1.1).sin() * 10.0 + (u * pi * 2.4).cos() * 4.0);
        mist_verbs.push(PATH_VERB_LINE);
        mist_pts.push((u * w, y));
    }
    mist_verbs.push(PATH_VERB_LINE);
    mist_pts.push((w, h));
    mist_verbs.push(PATH_VERB_CLOSE);
    enc.path_ex(with_alpha(col, 0.07 * inten), PathExOpts::default(), &mist_verbs, &mist_pts);
    // The ink blooms outward from where the newest key went down.
    let r = w.max(h) * 0.20 * inten;
    hit_bloom(enc, still, Some(1.25), |enc| {
        enc.circle(w * 0.5, h * 0.5, r, with_alpha(col, 0.30 * inten), FillOpts::default());
        enc.circle(w * 0.5, h * 0.5, r * 0.62, with_alpha(col, 0.20 * inten), FillOpts::default());
    })
}

fn emit_water_pond(enc: &mut Encoder, w: f32, h: f32, col: u32, inten: f32, still: bool, sensitive: bool) -> bool {
    let mut wrote = false;
    let (koi_x, koi_y) = (w * 0.50, h * 0.56);
    let koi_open = !still && enc.push();
    if koi_open {
        let amp = (w * 0.28 / 8.0).min(h * 0.18 / 5.0).max(0.5);
        wrote |= enc.anim_ambient(2, 0, [koi_x, koi_y, 0.30, amp, 0.0, 0.0]);
    }
    enc.ellipse(koi_x, koi_y, 28.0, 12.0, with_alpha(col, 0.16 * inten), FillOpts::default());
    enc.ellipse(koi_x, koi_y, 16.0, 7.0, with_alpha(col, 0.10 * inten), FillOpts::default());
    if koi_open {
        enc.pop();
    }

    let (drop_x, drop_y) = (w * 0.76, h * 0.42);
    let r0 = w.max(h) * 0.42 * inten;
    let r1 = w.max(h) * 0.31 * inten;
    if !still && enc.push() {
        let sx = [(0.0f32, 0.15f32.to_bits(), 0u8), (1600.0, 1.0f32.to_bits(), 0), (3400.0, 0.15f32.to_bits(), 0)];
        let sy = [(0.0f32, 0.15f32.to_bits(), 0u8), (1600.0, 1.0f32.to_bits(), 0), (3400.0, 0.15f32.to_bits(), 0)];
        let alpha = [(0.0f32, 0.0f32.to_bits(), 0u8), (300.0, 0.85f32.to_bits(), 0), (1600.0, 0.0f32.to_bits(), 0), (3400.0, 0.0f32.to_bits(), 0)];
        if enc.timeline(0, 3400.0, &[(3, &sx), (4, &sy), (5, &alpha)]) {
            wrote = true;
            enc.ellipse(drop_x, drop_y, r0, r0 * 0.82, with_alpha(col, 0.34 * inten), FillOpts { outline_width: Some(1.4), ..FillOpts::default() });
            enc.ellipse(drop_x, drop_y, r1, r1 * 0.82, with_alpha(col, 0.22 * inten), FillOpts { outline_width: Some(0.8), ..FillOpts::default() });
        }
        enc.pop();
    } else {
        let rest_r = r0 * 0.35;
        enc.ellipse(drop_x, drop_y, rest_r, rest_r * 0.82, with_alpha(col, 0.20 * inten), FillOpts { outline_width: Some(1.1), ..FillOpts::default() });
    }
    // A ripple opens where the newest key went down.
    let rr = w.max(h) * 0.22 * inten;
    wrote |= hit_bloom(enc, still || sensitive, None, |enc| {
        for (k, a, lw) in [(1.0f32, 0.34f32, 1.4f32), (0.7, 0.24, 1.0), (0.4, 0.16, 0.8)] {
            enc.ellipse(w * 0.5, h * 0.5, rr * k, rr * k * 0.82, with_alpha(col, a * inten), FillOpts { outline_width: Some(lw), ..FillOpts::default() });
        }
    });
    wrote
}

fn emit_constellation(enc: &mut Encoder, w: f32, h: f32, min_dim: f32, col: u32, inten: f32, still: bool) -> bool {
    let (cx, cy) = (w * 0.50, h * 0.56);
    let base_r = min_dim * 0.40;
    enc.circle(cx, cy, base_r, with_alpha(col, 0.22 * inten), FillOpts { outline_width: Some(0.85), ..FillOpts::default() });
    enc.circle(cx, cy, base_r * 0.68, with_alpha(col, 0.14 * inten), FillOpts { outline_width: Some(0.85), ..FillOpts::default() });

    let mut wrote = false;
    let ticks_open = !still && enc.push();
    if ticks_open {
        wrote |= enc.anim_ambient(4, 0, [cx, cy, 0.08, 1.0, 0.0, 0.0]);
    }
    let ticks = 24usize;
    for i in 0..ticks {
        let a = i as f32 * (core::f32::consts::TAU / ticks as f32);
        let major = i % 3 == 0;
        let r0 = base_r * 0.94;
        let r1 = base_r * if major { 1.05 } else { 1.0 };
        let (ca, sa) = (a.cos(), a.sin());
        enc.line(cx + ca * r0, cy + sa * r0, cx + ca * r1, cy + sa * r1, if major { 1.0 } else { 0.55 }, with_alpha(col, 0.24 * inten));
    }
    if ticks_open {
        enc.pop();
    }

    // Default Orion-like static constellation (recent key polyline is intentionally omitted for privacy).
    let stars = [
        (w * 0.22, h * 0.42),
        (w * 0.36, h * 0.56),
        (w * 0.48, h * 0.52),
        (w * 0.64, h * 0.38),
        (w * 0.78, h * 0.62),
    ];
    let dash_col = with_alpha(col, 0.32 * inten);
    for seg in stars.windows(2) {
        let (dx, dy) = (seg[1].0 - seg[0].0, seg[1].1 - seg[0].1);
        let len = dx.hypot(dy);
        if len > 0.5 {
            let step = 6.0f32;
            let mut d = 0.0f32;
            while d < len {
                let d1 = (d + 3.5).min(len);
                let (u0, u1) = (d / len, d1 / len);
                enc.line(seg[0].0 + dx * u0, seg[0].1 + dy * u0, seg[0].0 + dx * u1, seg[0].1 + dy * u1, 0.9, dash_col);
                d += step;
            }
        }
    }
    for (sx, sy) in stars {
        enc.circle(sx, sy, 8.0, with_alpha(col, 0.16 * inten), FillOpts::default());
        enc.circle(sx, sy, 4.5, with_alpha(col, 0.30 * inten), FillOpts::default());
        enc.circle(sx, sy, 2.0, with_alpha(WHITE, 0.85 * inten), FillOpts::default());
    }
    wrote
}

fn emit_snowfall(enc: &mut Encoder, w: f32, h: f32, col: u32, inten: f32, react: f32, sensitive: bool, still: bool) -> bool {
    let mut flakes = [(0.0f32, 0.0f32, 0.0f32); 26];
    let mut rng: u64 = 0x2026_1202_CAFE_BABE;
    for slot in &mut flakes {
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let bx = ((rng >> 33) & 0xFFFF) as f32 / 65535.0;
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let by = ((rng >> 33) & 0xFFFF) as f32 / 65535.0;
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let rad = 1.4 + ((rng >> 33) & 0xFF) as f32 / 255.0 * 2.4;
        *slot = (bx * w, by * h, rad);
    }

    if still {
        for (fx, fy, rad) in flakes {
            enc.circle(fx, fy, rad * 1.4, with_alpha(col, 0.22 * inten), FillOpts::default());
            enc.circle(fx, fy, rad, with_alpha(col, 0.72 * inten), FillOpts::default());
        }
        return false;
    }

    let mut wrote = false;
    if enc.push() {
        enc.clip(0.0, 0.0, w, h);
        for (layer, speed) in [(0usize, 0.055f32), (1usize, 0.085f32)] {
            if enc.push() {
                // `ANIM_AMBIENT kind=7 scroll`: tiled across full keyboard width (`y` and `y - h`) for seamless wrap.
                wrote |= enc.anim_ambient(7, 0, [0.0, h, speed, 1.0, 0.0, 0.0]);
                for (i, &(fx, fy, rad)) in flakes.iter().enumerate() {
                    if i % 2 != layer {
                        continue;
                    }
                    for dy in [0.0f32, -h] {
                        enc.circle(fx, fy + dy, rad * 1.4, with_alpha(col, 0.22 * inten), FillOpts::default());
                        enc.circle(fx, fy + dy, rad, with_alpha(col, 0.72 * inten), FillOpts::default());
                    }
                }
                enc.pop();
            }
        }
        enc.pop();
    }
    if !sensitive && react > 0.0 {
        let palette = [
            with_alpha(col, 0.75 * inten),
            with_alpha(col, 0.60 * inten),
            with_alpha(WHITE, 0.70 * inten),
            with_alpha(col, 0.50 * inten),
        ];
        wrote |= enc.emitter(
            [3, 2, 0],
            ParticleShape::Circle,
            BlendMode::SrcOver,
            6,
            0,
            [550.0, (3.2 * inten).clamp(1.5, 8.0), (40.0 * react).clamp(8.0, 120.0), core::f32::consts::PI],
            palette,
            u16::MAX,
            0,
        );
    }
    wrote
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_parses_validates_and_passes_flicker_gate() {
        for kind in &SCENE_KINDS[1..] {
            let mut tm = ThemeModel::default();
            let mut later = Vec::new();
            let line = format!("{kind} 1.2x react 0.9x #5B8A86 / #7DB3AE");
            let mut words = Words::new(&line);
            tm.apply_scene(&mut words, &mut later).expect("parses");
            words.finish().expect("no extra words");

            let layout = LayoutState { view_w: 402.0, view_h: 297.0, ..LayoutState::default() };
            let pal = &tm.light;
            let mut enc = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
            let animated = emit_scene(&mut enc, &tm, pal, &layout);
            assert!(enc.op_count() > 0, "{kind} emitted 0 ops");
            assert_eq!(enc.dropped_ops, 0, "{kind} dropped ops");
            let mdl = enc.finish();
            let hdr = validate_with_max_version(&mdl, 1 << 20, u16::MAX, VERSION_V3)
                .unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            let sc = tm.scene.as_ref().unwrap();
            assert_eq!(hdr.version >= VERSION_V3, sc.writes_v3(), "{kind} v3 mismatch");
            assert_eq!(animated, sc.is_live(), "{kind} live mismatch");

            // The gate reads the drawn list itself; feeding it the list's timelines as model ops too counted each twice.
            // The scene's own list is replayed under typing at every pace and the pictures counted (WCAG 2.3.1), over a black
            // and a white backdrop: what it makes is a flash or it is not.
            let mut budget = super::flash::Budget::new(super::flash::WORK_CAP, None);
            let v = super::flash::measure_list(&mdl, &mut budget).unwrap_or_else(|e| panic!("{kind}: {e}"));
            super::gates::verdict(&v, kind).unwrap_or_else(|g| panic!("{kind} flicker gate: {}", g.why));
        }
    }
}
