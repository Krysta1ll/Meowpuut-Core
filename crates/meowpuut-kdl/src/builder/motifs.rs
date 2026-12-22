//! `surface { motifs }` (plan C7a): the 16 parametric zero-text motifs of the deck, ported from iOS
//! `UgcMotifRenderer.drawMotif` (`Sources/UgcV6Engine.swift`). A motif is drawn in a scope of its own, turned about
//! its centre, with strokes in the iOS thin / bold widths (`0.055 r`, `0.085 r`, round caps and joins).
//! [`draw_motif`] is the one drawer; `keycap { artisan }` (C7b) calls the same.

use super::ugc::parse_hex;
use super::*;

/// `ugc_schema::MOTIF_KINDS`.
pub(crate) const MOTIF_KINDS: [&str; 16] = [
    "mountainRange", "moonPhase", "waveCrest", "sunburst", "compassRose", "archway", "honeycomb", "circuitTrace",
    "pawSeal", "toriiGate", "enamelCrest", "lotusPetal", "constellationMap", "musicStaff", "waxSeal", "bambooLeaf",
];
const MAX_MOTIFS: usize = 8;

/// One `motifs { … }` line.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Motif {
    /// Index into [`MOTIF_KINDS`].
    pub kind: u8,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    /// Degrees, clockwise.
    pub rotation: f32,
    pub color: (u32, u32),
    pub opacity: f32,
}

pub(crate) fn pct_or_unit(tok: &str) -> Option<f32> {
    let t = tok.trim();
    if let Some(p) = t.strip_suffix('%') {
        return p.parse::<f32>().ok().map(|v| v / 100.0);
    }
    let bare = t.strip_suffix('x').or_else(|| t.strip_suffix("pt")).or_else(|| t.strip_suffix("px")).unwrap_or(t);
    let v = bare.parse::<f32>().ok()?;
    Some(if v > 2.0 && v <= 150.0 { v / 100.0 } else { v })
}

/// `<kind> [at X Y] [scale Nx] [rot N] [#LIGHT [/ #DARK]] [@ OPACITY]` (`ugc_dsl.rs` `parse_motif_line`).
pub(crate) fn parse_motif(line: &str) -> Result<Motif, LineProblem> {
    let bad = |t: &str| LineProblem::UnknownValue(t.into());
    let (body, opacity) = match line.rsplit_once('@') {
        Some((b, o)) => {
            let first = o.split_whitespace().next();
            (b, first.map(|t| pct_or_unit(t).ok_or_else(|| bad(t))).transpose()?.unwrap_or(0.35))
        }
        None => (line, 0.35),
    };
    let toks: Vec<&str> = body.split_whitespace().collect();
    let kind_name = *toks.first().ok_or(LineProblem::MissingValue("motif"))?;
    let kind = MOTIF_KINDS.iter().position(|k| *k == kind_name).ok_or_else(|| bad(kind_name))? as u8;
    let n = toks.len();
    let hex = |t: &str| parse_hex(t).is_some();
    let (color, end) = if n >= 4 && toks[n - 2] == "/" && hex(toks[n - 1]) && hex(toks[n - 3]) {
        ((parse_hex(toks[n - 3]).unwrap_or(0), parse_hex(toks[n - 1]).unwrap_or(0)), n - 3)
    } else if n >= 2 && hex(toks[n - 1]) {
        let c = parse_hex(toks[n - 1]).unwrap_or(0);
        ((c, c), n - 1)
    } else {
        ((0x8E9A_AFFF, 0x8E9A_AFFF), n)
    };
    let mut m = Motif { kind, x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, color, opacity: opacity.clamp(0.0, 1.0) };
    let params = &toks[1..end];
    let arg = |i: usize, what: &'static str| params.get(i).copied().ok_or(LineProblem::MissingValue(what));
    let plain = |t: &str, unit: &str| t.strip_suffix(unit).unwrap_or(t).parse::<f32>().ok().ok_or_else(|| bad(t));
    let mut i = 0;
    while i < params.len() {
        match params[i] {
            "at" => {
                m.x = pct_or_unit(arg(i + 1, "x")?).ok_or_else(|| bad(params[i + 1]))?;
                m.y = pct_or_unit(arg(i + 2, "y")?).ok_or_else(|| bad(params[i + 2]))?;
                i += 3;
            }
            "scale" => {
                m.scale = plain(arg(i + 1, "scale")?, "x")?;
                i += 2;
            }
            "rot" | "rotation" | "angle" => {
                m.rotation = plain(arg(i + 1, "rot")?, "deg")?;
                i += 2;
            }
            _ => i += 1,
        }
    }
    m.x = m.x.clamp(-0.25, 1.25);
    m.y = m.y.clamp(-0.25, 1.25);
    m.scale = m.scale.clamp(0.2, 3.0);
    Ok(m)
}

impl ThemeModel {
    pub(crate) fn apply_motif_line(&mut self, line: &str) -> Result<(), LineProblem> {
        let motif = parse_motif(line)?;
        if self.motifs.len() >= MAX_MOTIFS {
            return Err(LineProblem::UnknownValue(format!("more than {MAX_MOTIFS} motifs")));
        }
        self.motifs.push(motif);
        Ok(())
    }
}

/// The deck's motifs: radius `0.22 * min(view)` times each one's scale (iOS `drawMotifs`).
pub(crate) fn emit_motifs(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState) {
    let (w, h) = (layout.view_w, layout.view_h);
    let base = w.min(h) * 0.22;
    for m in &tm.motifs {
        let color = if layout.dark { m.color.1 } else { m.color.0 };
        draw_motif(enc, m.kind, (m.x * w, m.y * h), base * m.scale, m.rotation, color, m.opacity);
    }
}

type Pt = (f32, f32);

/// Appends an arc (`a0` to `a1` radians, either direction) as cubic segments; `connect` joins it to the current point
/// with a line (what `Path.addArc` does), else it starts a subpath.
pub(crate) fn arc(verbs: &mut Vec<u8>, pts: &mut Vec<Pt>, c: Pt, r: f32, a0: f32, a1: f32, connect: bool) {
    let at = |a: f32| (c.0 + r * a.cos(), c.1 + r * a.sin());
    let start = at(a0);
    verbs.push(if connect { PATH_VERB_LINE } else { PATH_VERB_MOVE });
    pts.push(start);
    let steps = ((a1 - a0).abs() / core::f32::consts::FRAC_PI_2).ceil().max(1.0) as usize;
    let d = (a1 - a0) / steps as f32;
    let k = 4.0 / 3.0 * (d / 4.0).tan();
    for s in 0..steps {
        let (t0, t1) = (a0 + d * s as f32, a0 + d * (s + 1) as f32);
        let (p0, p3) = (at(t0), at(t1));
        let p1 = (p0.0 - k * r * t0.sin(), p0.1 + k * r * t0.cos());
        let p2 = (p3.0 + k * r * t1.sin(), p3.1 - k * r * t1.cos());
        verbs.push(PATH_VERB_CUBIC);
        pts.extend([p1, p2, p3]);
    }
}

struct Pen<'a> {
    enc: &'a mut Encoder,
    color: u32,
    opacity: f32,
    thin: f32,
    bold: f32,
}

impl Pen<'_> {
    /// The motif's colour at `a` of its own strength under the motif's opacity.
    fn col(&self, a: f32) -> u32 {
        let own = (self.color & 0xFF) as f32 / 255.0;
        with_alpha(self.color, own * self.opacity * a)
    }

    fn path(&mut self, verbs: &[u8], pts: &[Pt], width: f32, a: f32) {
        let opts = PathExOpts { stroke_width: width, cap: PATH_CAP_ROUND, join: PATH_JOIN_ROUND, ..PathExOpts::default() };
        self.enc.path_ex(self.col(a), opts, verbs, pts);
    }

    fn stroke_poly(&mut self, pts: &[Pt], closed: bool, width: f32, a: f32) {
        let mut verbs = vec![PATH_VERB_MOVE];
        verbs.extend(std::iter::repeat_n(PATH_VERB_LINE, pts.len() - 1));
        if closed {
            verbs.push(PATH_VERB_CLOSE);
        }
        self.path(&verbs, pts, width, a);
    }

    fn fill_poly(&mut self, pts: &[Pt], a: f32) {
        let mut verbs = vec![PATH_VERB_MOVE];
        verbs.extend(std::iter::repeat_n(PATH_VERB_LINE, pts.len() - 1));
        verbs.push(PATH_VERB_CLOSE);
        self.path(&verbs, pts, 0.0, a);
    }

    fn ring(&mut self, c: Pt, rx: f32, ry: f32, width: f32, a: f32) {
        let col = self.col(a);
        self.enc.ellipse(c.0, c.1, rx, ry, col, FillOpts { outline_width: Some(width), ..FillOpts::default() });
    }

    fn disc(&mut self, c: Pt, rx: f32, ry: f32, a: f32) {
        let col = self.col(a);
        self.enc.ellipse(c.0, c.1, rx, ry, col, FillOpts::default());
    }
}

/// Draws motif `kind` (index into [`MOTIF_KINDS`]) of radius `r` about `center`, turned `rotation_deg` clockwise.
pub(crate) fn draw_motif(enc: &mut Encoder, kind: u8, center: Pt, r: f32, rotation_deg: f32, color: u32, opacity: f32) {
    if r <= 2.0 || opacity <= 0.01 || !enc.push() {
        return;
    }
    enc.translate(center.0, center.1);
    if rotation_deg.abs() > 0.01 {
        enc.rotate(rotation_deg.to_radians());
    }
    let mut p = Pen { enc, color, opacity, thin: (r * 0.055).max(1.0), bold: (r * 0.085).max(1.3) };
    let (thin, bold) = (p.thin, p.bold);
    let pi = core::f32::consts::PI;
    let deg = f32::to_radians;
    match MOTIF_KINDS.get(usize::from(kind)).copied().unwrap_or("") {
        "mountainRange" => {
            let verbs = [PATH_VERB_MOVE, PATH_VERB_QUAD, PATH_VERB_QUAD, PATH_VERB_QUAD, PATH_VERB_CLOSE];
            let back = [(-1.15, 0.42), (-0.72, -0.05), (-0.25, -0.36), (0.08, -0.08), (0.42, 0.18), (0.82, -0.22), (1.15, 0.42)].map(|(x, y)| (x * r, y * r));
            p.path(&verbs, &back, 0.0, 0.32);
            let front = [(-1.05, 0.45), (-0.35, -0.12), (0.18, -0.52), (0.98, 0.45)].map(|(x, y)| (x * r, y * r));
            p.stroke_poly(&front, false, bold, 1.0);
            let col = p.col(0.45);
            p.enc.rect(-r * 0.9, r * 0.30, r * 1.8, (r * 0.06).max(1.2), col, FillOpts::default());
        }
        "moonPhase" => {
            p.ring((0.0, 0.0), r * 0.72, r * 0.72, thin, 0.42);
            let (mut verbs, mut pts) = (Vec::new(), Vec::new());
            arc(&mut verbs, &mut pts, (0.0, 0.0), r * 0.48, deg(-55.0), deg(235.0), false);
            arc(&mut verbs, &mut pts, (r * 0.20, -r * 0.08), r * 0.40, deg(215.0), deg(-35.0), true);
            verbs.push(PATH_VERB_CLOSE);
            p.path(&verbs, &pts, 0.0, 1.0);
        }
        "waveCrest" => {
            for row in 0..3i32 {
                let y_off = (row - 1) as f32 * r * 0.36;
                for col in -1..=1i32 {
                    let cx = col as f32 * r * 0.68 + if row % 2 == 1 { r * 0.34 } else { 0.0 };
                    for k in 1..=2 {
                        let (mut verbs, mut pts) = (Vec::new(), Vec::new());
                        arc(&mut verbs, &mut pts, (cx, y_off + r * 0.2), r * 0.34 * k as f32 / 2.0, deg(195.0), deg(345.0), false);
                        p.path(&verbs, &pts, thin, 1.0);
                    }
                }
            }
        }
        "sunburst" => {
            p.ring((0.0, 0.0), r * 0.26, r * 0.26, bold, 1.0);
            for i in 0..12 {
                let a = i as f32 * pi / 6.0;
                let (r1, r2) = if i % 2 == 0 { (0.36, 0.88) } else { (0.46, 0.68) };
                p.stroke_poly(&[(a.cos() * r * r1, a.sin() * r * r1), (a.cos() * r * r2, a.sin() * r * r2)], false, thin, 1.0);
            }
        }
        "compassRose" => {
            p.ring((0.0, 0.0), r * 0.78, r * 0.78, thin, 0.45);
            for i in 0..4 {
                let a = i as f32 * pi / 2.0;
                let tip = (a.cos() * r * 0.85, a.sin() * r * 0.85);
                let l = ((a + 0.35).cos() * r * 0.18, (a + 0.35).sin() * r * 0.18);
                let rr = ((a - 0.35).cos() * r * 0.18, (a - 0.35).sin() * r * 0.18);
                p.fill_poly(&[tip, l, rr], if i == 0 { 1.0 } else { 0.55 });
            }
        }
        "archway" => {
            for (half, cy, a_out, width) in [(0.52, -0.10, 1.0, bold), (0.34, -0.08, 0.5, thin)] {
                let (mut verbs, mut pts) = (vec![PATH_VERB_MOVE], vec![(-r * half, r * 0.68)]);
                verbs.push(PATH_VERB_LINE);
                pts.push((-r * half, r * cy));
                arc(&mut verbs, &mut pts, (0.0, r * cy), r * half, pi, 2.0 * pi, true);
                verbs.push(PATH_VERB_LINE);
                pts.push((r * half, r * 0.68));
                p.path(&verbs, &pts, width, a_out);
            }
        }
        "honeycomb" => {
            let hr = r * 0.32;
            for (ox, oy) in [(0.0, 0.0), (0.0, -hr * 1.75), (0.0, hr * 1.75), (-hr * 1.52, -hr * 0.88), (hr * 1.52, -hr * 0.88), (-hr * 1.52, hr * 0.88), (hr * 1.52, hr * 0.88)] {
                let hex: Vec<Pt> = (0..6).map(|k| (ox + (k as f32 * pi / 3.0).cos() * hr * 0.92, oy + (k as f32 * pi / 3.0).sin() * hr * 0.92)).collect();
                p.stroke_poly(&hex, true, thin, 1.0);
            }
        }
        "circuitTrace" => {
            let routes: [&[Pt]; 3] = [
                &[(-0.85, -0.35), (-0.30, -0.35), (-0.05, -0.10), (0.55, -0.10), (0.80, -0.35)],
                &[(-0.75, 0.32), (-0.20, 0.32), (0.10, 0.08), (0.78, 0.08)],
                &[(-0.10, 0.62), (0.18, 0.34), (0.62, 0.34)],
            ];
            for route in routes {
                let pts: Vec<Pt> = route.iter().map(|&(x, y)| (x * r, y * r)).collect();
                p.stroke_poly(&pts, false, bold, 1.0);
                for v in [pts[0], pts[pts.len() - 1]] {
                    p.disc(v, r * 0.09, r * 0.09, 1.0);
                }
            }
        }
        "pawSeal" => {
            let col = p.col(1.0);
            p.enc.rrect(-r * 0.68, -r * 0.68, r * 1.36, r * 1.36, r * 0.24, col, FillOpts { outline_width: Some(bold), ..FillOpts::default() });
            p.disc((0.0, r * 0.19), r * 0.28, r * 0.21, 1.0);
            for (tx, ty) in [(-0.34, -0.22), (-0.12, -0.36), (0.12, -0.36), (0.34, -0.22)] {
                p.disc((tx * r, ty * r), r * 0.11, r * 0.14, 1.0);
            }
        }
        "toriiGate" => {
            let verbs = [PATH_VERB_MOVE, PATH_VERB_QUAD];
            p.path(&verbs, &[(-r * 0.88, -r * 0.48), (0.0, -r * 0.34), (r * 0.88, -r * 0.48)], bold, 1.0);
            p.stroke_poly(&[(-r * 0.68, -r * 0.18), (r * 0.68, -r * 0.18)], false, thin, 1.0);
            for px in [-0.46f32, 0.46] {
                p.stroke_poly(&[(px * r, -r * 0.44), (px * 1.08 * r, r * 0.68)], false, bold, 1.0);
            }
        }
        "enamelCrest" => {
            for k in 0..8 {
                if p.enc.push() {
                    p.enc.rotate(k as f32 * pi / 4.0);
                    p.ring((0.0, -r * 0.36), r * 0.18, r * 0.36, thin, 1.0);
                    p.enc.pop();
                }
            }
            p.disc((0.0, 0.0), r * 0.18, r * 0.18, 1.0);
        }
        "lotusPetal" => {
            for a in [-52.0f32, -26.0, 0.0, 26.0, 52.0] {
                if p.enc.push() {
                    p.enc.translate(0.0, r * 0.34);
                    p.enc.rotate(deg(a));
                    let verbs = [PATH_VERB_MOVE, PATH_VERB_QUAD, PATH_VERB_QUAD];
                    p.path(&verbs, &[(0.0, 0.0), (-r * 0.34, -r * 0.42), (0.0, -r * 0.85), (r * 0.34, -r * 0.42), (0.0, 0.0)], thin, 1.0);
                    p.enc.pop();
                }
            }
        }
        "constellationMap" => {
            let stars: Vec<Pt> = [(-0.72, 0.25), (-0.34, -0.28), (0.05, -0.08), (0.42, -0.44), (0.74, 0.14), (0.22, 0.42)].iter().map(|&(x, y)| (x * r, y * r)).collect();
            p.stroke_poly(&stars, false, thin, 0.6);
            for &s in &stars {
                p.disc(s, r * 0.08, r * 0.08, 1.0);
            }
        }
        "musicStaff" => {
            for row in -2..=2i32 {
                let y = row as f32 * r * 0.16;
                let verbs = [PATH_VERB_MOVE, PATH_VERB_CUBIC];
                p.path(&verbs, &[(-r * 0.95, y), (-r * 0.32, y - r * 0.22), (r * 0.32, y + r * 0.22), (r * 0.95, y)], thin, 0.55);
            }
            for nx in [-0.36f32, 0.28] {
                p.disc((nx * r, 0.0), r * 0.11, r * 0.08, 1.0);
            }
        }
        "waxSeal" => {
            let rim: Vec<Pt> = (0..16).map(|i| {
                let a = i as f32 * pi / 8.0;
                let rr = r * if i % 2 == 0 { 0.74 } else { 0.64 };
                (a.cos() * rr, a.sin() * rr)
            }).collect();
            p.fill_poly(&rim, 0.28);
            p.stroke_poly(&rim, true, bold, 1.0);
            p.ring((0.0, 0.0), r * 0.42, r * 0.42, thin, 1.0);
        }
        "bambooLeaf" => {
            let verbs = [PATH_VERB_MOVE, PATH_VERB_QUAD];
            p.path(&verbs, &[(-r * 0.35, r * 0.72), (-r * 0.18, 0.0), (r * 0.12, -r * 0.72)], bold, 1.0);
            for (lx, ly, ang) in [(-0.10f32, -0.22f32, 32.0f32), (-0.18, 0.12, -38.0), (0.04, -0.45, 48.0)] {
                if p.enc.push() {
                    p.enc.translate(lx * r, ly * r);
                    p.enc.rotate(deg(ang));
                    let verbs = [PATH_VERB_MOVE, PATH_VERB_QUAD, PATH_VERB_QUAD, PATH_VERB_CLOSE];
                    p.path(&verbs, &[(0.0, 0.0), (r * 0.28, -r * 0.18), (r * 0.62, 0.0), (r * 0.28, r * 0.14), (0.0, 0.0)], 0.0, 1.0);
                    p.enc.pop();
                }
            }
        }
        _ => {}
    }
    enc.pop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_motif_line_reads_like_the_legacy_grammar() {
        let m = parse_motif("mountainRange at 30% 84% scale 0.85x rot -10deg #C9A96E / #DFC189 @ 22%").expect("parses");
        assert_eq!((m.kind, m.x, m.y, m.scale, m.rotation, m.opacity), (0, 0.3, 0.84, 0.85, -10.0, 0.22));
        assert_eq!(m.color, (0xC9A9_6EFF, 0xDFC1_89FF));
        let d = parse_motif("pawSeal").expect("defaults");
        assert_eq!((d.x, d.y, d.scale, d.opacity, d.color.0), (0.5, 0.5, 1.0, 0.35, 0x8E9A_AFFF));
        assert!(parse_motif("volcano at 50% 50%").is_err());
        assert!(parse_motif("moonPhase at 50%").is_err());
    }

    #[test]
    fn every_motif_draws_and_validates_light_dark_and_turned() {
        for (i, name) in MOTIF_KINDS.iter().enumerate() {
            for rot in [0.0, -10.0, 37.5] {
                let mut tm = ThemeModel::default();
                tm.apply_motif_line(&format!("{name} at 50% 50% scale 1.2x rot {rot}deg #C9A96E / #DFC189 @ 40%")).expect("parses");
                for dark in [false, true] {
                    let layout = LayoutState { view_w: 402.0, view_h: 297.0, dark, ..LayoutState::default() };
                    let mut e = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
                    emit_motifs(&mut e, &tm, &layout);
                    assert!(e.op_count() >= 3, "motif {i} {name} drew {} ops", e.op_count());
                    assert_eq!(e.dropped_ops, 0, "{name}");
                    let bytes = e.finish();
                    meowpuut_script::drawlist::validate(&bytes, 1 << 20, u16::MAX).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                }
            }
        }
    }

    #[test]
    fn a_tiny_or_invisible_motif_draws_nothing() {
        let mut e = Encoder::new(100.0, 100.0, BudgetCfg::KEYBOARD_THEME);
        draw_motif(&mut e, 0, (50.0, 50.0), 2.0, 0.0, 0xFFFF_FFFF, 0.5);
        draw_motif(&mut e, 0, (50.0, 50.0), 30.0, 0.0, 0xFFFF_FFFF, 0.0);
        assert_eq!(e.op_count(), 0);
    }

    #[test]
    fn eight_motifs_at_most() {
        let mut tm = ThemeModel::default();
        for _ in 0..8 {
            tm.apply_motif_line("sunburst at 50% 50%").expect("room");
        }
        assert!(tm.apply_motif_line("sunburst at 50% 50%").is_err());
    }
}
