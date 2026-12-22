//! Layout checks for the studio (CORE_API C8, PLAN §2.7) on boxes the host
//! hands over: every key's frame, hit polygon and z after layout (MLY1), as
//! the arranger or a drag produced them. Thresholds live here so three hosts
//! agree. The checker is pure and cheap enough to run on every drag step;
//! the width matrix of the save step calls it once per width.
//!
//! Hit areas must never overlap (`E-LAY-002`). Pictures may overlap when a
//! `z` is declared; the covered part is cut out of the lower hit area and
//! reported as a warning ([`STACK_WARNING`], code owned by C0).

/// `W-LAY-0xx` for "drawn over a lower key": C0 has not assigned the number.
pub const STACK_WARNING: &str = "W-LAY-STACK";

#[derive(Clone, Copy, Debug)]
pub struct Thresholds {
    pub draw_w: f32,
    pub draw_h: f32,
    pub hit_w: f32,
    pub hit_h: f32,
    pub space_hit_w: f32,
    pub return_delete_min: f32,
    /// Hit areas may share at most this much penetration depth (points).
    pub overlap: f32,
    pub edge: f32,
    pub candidate_track: f32,
}

impl Default for Thresholds {
    fn default() -> Thresholds {
        Thresholds { draw_w: 22.0, draw_h: 26.0, hit_w: 28.0, hit_h: 36.0, space_hit_w: 96.0, return_delete_min: 36.0, overlap: 0.5, edge: 2.0, candidate_track: 120.0 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxRole {
    Character,
    Space,
    Return,
    Delete,
    Other,
}

/// One key as laid out. Angles are clockwise radians (MLY1).
#[derive(Clone, Debug)]
pub struct KeyBox {
    /// `key:r.c`
    pub part: String,
    pub role: BoxRole,
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
    /// The hit area as a convex polygon in view points; empty = the frame.
    pub hit: Vec<(f32, f32)>,
    pub z: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct ViewSize {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Error,
    Warning,
}

#[derive(Clone, Debug)]
pub struct LayoutIssue {
    pub code: &'static str,
    pub level: Level,
    /// The parts to put the red frame on.
    pub parts: Vec<String>,
    pub measured: f32,
    pub required: f32,
    pub fix: String,
    /// What the checker measured, in words, when it has no single number to give.
    pub detail: String,
}

fn quad(b: &KeyBox) -> Vec<(f32, f32)> {
    if !b.hit.is_empty() {
        return b.hit.clone();
    }
    let (s, c) = b.angle.sin_cos();
    let (hw, hh) = (b.w / 2.0, b.h / 2.0);
    [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].iter().map(|&(x, y)| (b.cx + x * c - y * s, b.cy + x * s + y * c)).collect()
}

fn extent(poly: &[(f32, f32)]) -> (f32, f32) {
    let xs = poly.iter().map(|p| p.0);
    let ys = poly.iter().map(|p| p.1);
    (xs.clone().fold(f32::MIN, f32::max) - xs.fold(f32::MAX, f32::min), ys.clone().fold(f32::MIN, f32::max) - ys.fold(f32::MAX, f32::min))
}

/// Penetration depth of two convex polygons (SAT); 0 when they only touch.
pub fn penetration(a: &[(f32, f32)], b: &[(f32, f32)]) -> f32 {
    let mut depth = f32::MAX;
    for poly in [a, b] {
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let (nx, ny) = (q.1 - p.1, p.0 - q.0);
            let len = nx.hypot(ny);
            if len == 0.0 {
                continue;
            }
            let project = |s: &[(f32, f32)]| s.iter().map(|v| (v.0 * nx + v.1 * ny) / len).fold((f32::MAX, f32::MIN), |(lo, hi), d| (lo.min(d), hi.max(d)));
            let ((a0, a1), (b0, b1)) = (project(a), project(b));
            let overlap = a1.min(b1) - a0.max(b0);
            if overlap <= 0.0 {
                return 0.0;
            }
            depth = depth.min(overlap);
        }
    }
    if depth == f32::MAX { 0.0 } else { depth }
}

/// The issues of one layout. NaN or infinite boxes are `E-LAY-008`.
pub fn check(boxes: &[KeyBox], view: ViewSize, t: &Thresholds) -> Vec<LayoutIssue> {
    let mut out = Vec::new();
    let mut polys: Vec<Vec<(f32, f32)>> = Vec::with_capacity(boxes.len());
    for b in boxes {
        let finite = [b.cx, b.cy, b.w, b.h, b.angle].iter().all(|v| v.is_finite()) && b.hit.iter().all(|p| p.0.is_finite() && p.1.is_finite());
        if !finite {
            out.push(LayoutIssue { code: "E-LAY-008", level: Level::Error, parts: vec![b.part.clone()], measured: f32::NAN, required: 0.0, fix: "use finite numbers for this key's box.".into(), detail: String::new() });
        }
        polys.push(if finite { quad(b) } else { Vec::new() });
    }
    for (b, poly) in boxes.iter().zip(&polys) {
        if poly.is_empty() {
            continue;
        }
        let (hit_w, hit_h) = extent(poly);
        let (draw_w, draw_h) = (b.w, b.h);
        let mut push = |code, measured: f32, required: f32, fix: &str| {
            out.push(LayoutIssue { code, level: Level::Error, parts: vec![b.part.clone()], measured, required, fix: fix.into(), detail: String::new() });
        };
        // Sizes are measured in the key's own frame, so a rotated key is not blamed for its bounding box.
        let (lw, lh) = if b.hit.is_empty() { (draw_w, draw_h) } else { (hit_w, hit_h) };
        if draw_w < t.draw_w || draw_h < t.draw_h {
            push("E-LAY-004", draw_w.min(draw_h), t.draw_w.min(t.draw_h), "make the key at least 22 by 26 points.");
        } else if lw < t.hit_w || lh < t.hit_h {
            push("E-LAY-004", lw.min(lh), t.hit_w.min(t.hit_h), "make the touch area at least 28 by 36 points.");
        }
        match b.role {
            BoxRole::Space if lw < t.space_hit_w => push("E-LAY-004", lw, t.space_hit_w, "make the space bar's touch area at least 96 points wide."),
            BoxRole::Return | BoxRole::Delete if lw.min(lh) < t.return_delete_min => push("E-LAY-004", lw.min(lh), t.return_delete_min, "make return and delete at least 36 points on each side."),
            _ => {}
        }
        let (minx, maxx) = (poly.iter().map(|p| p.0).fold(f32::MAX, f32::min), poly.iter().map(|p| p.0).fold(f32::MIN, f32::max));
        let (miny, maxy) = (poly.iter().map(|p| p.1).fold(f32::MAX, f32::min), poly.iter().map(|p| p.1).fold(f32::MIN, f32::max));
        let gap = minx.min(view.w - maxx).min(miny).min(view.h - maxy);
        if gap < t.edge {
            push("E-LAY-003", gap, t.edge, "keep the key inside the keyboard with at least 2 points to the edge.");
        }
    }
    for i in 0..boxes.len() {
        for j in i + 1..boxes.len() {
            if polys[i].is_empty() || polys[j].is_empty() {
                continue;
            }
            let depth = penetration(&polys[i], &polys[j]);
            if depth <= t.overlap {
                continue;
            }
            let parts = vec![boxes[i].part.clone(), boxes[j].part.clone()];
            if boxes[i].z == boxes[j].z {
                out.push(LayoutIssue { code: "E-LAY-002", level: Level::Error, parts, measured: depth, required: t.overlap, fix: "move one key so their touch areas do not overlap, or give one a higher `z` to stack it.".into(), detail: String::new() });
            } else {
                out.push(LayoutIssue { code: STACK_WARNING, level: Level::Warning, parts, measured: depth, required: t.overlap, fix: "the higher key covers the lower one's touch area there; move it if that is not intended.".into(), detail: String::new() });
            }
        }
    }
    out
}

/// `E-LAY-006` (v1 candidate rule): the track length for the candidate bar.
pub fn check_candidate_track(width: f32, t: &Thresholds) -> Option<LayoutIssue> {
    (width < t.candidate_track).then(|| LayoutIssue {
        code: "E-LAY-006",
        level: Level::Error,
        parts: vec!["candidates".into()],
        measured: width,
        required: t.candidate_track,
        fix: "make the candidate track at least 120 points long.".into(),
        detail: String::new(),
    })
}
