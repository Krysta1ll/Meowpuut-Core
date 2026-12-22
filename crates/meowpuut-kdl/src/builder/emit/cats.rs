//! The perched and edge cats: where they sit on the bar's glass and how they are drawn.
//!
//! A port of iOS BarFrame (KeyboardGeometry.swift) and CatArrangement / GlassEdge
//! (Sources/CatSprites.swift), idle state. Frames are in points; `glass` is the bar rect and the
//! unit `s` is iOS's phone scale (glass height 46 * s).

use super::*;

/// The bar's glass outline as the cats see it; iOS seats cats on the flat (pixel) bar as on a capsule.
#[derive(Clone, Copy)]
pub(crate) enum CatEdge {
    Capsule,
    Wave,
    Cloud,
}

pub(crate) fn glass_shape_name<'a>(tm: &'a ThemeModel, layout: &LayoutState) -> &'a str {
    match layout.glass_shape_override {
        1 => "capsule",
        2 => "wave",
        3 => "cloud",
        _ => tm.glass_shape.as_str(),
    }
}

pub(crate) fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl CatEdge {
    pub(crate) fn of(tm: &ThemeModel, layout: &LayoutState) -> Self {
        match glass_shape_name(tm, layout) {
            "wave" => Self::Wave,
            "cloud" => Self::Cloud,
            _ => Self::Capsule,
        }
    }

    /// Top of the band the candidates sit in, as a fraction of the glass height (the bar's `rim`).
    pub(crate) fn band_top(self) -> f64 {
        match self {
            Self::Capsule => 0.0,
            Self::Wave => 0.065,
            Self::Cloud => 0.16,
        }
    }

    fn end_radius(self, h: f64) -> f64 {
        match self {
            Self::Capsule => h / 2.0,
            Self::Wave => h / 2.0 - 0.065 * h,
            Self::Cloud => 0.42 * h,
        }
    }

    /// The edge's y below the top of the glass rect at `x` from its left end.
    fn top(self, w: f64, h: f64, x: f64) -> f64 {
        fn round_end(d: f64, r: f64, top: f64) -> f64 {
            let inside = d.clamp(0.0, r.max(0.0));
            top + r - (r * r - (r - inside) * (r - inside)).sqrt()
        }
        let from_end = x.min(w - x);
        match self {
            Self::Capsule => round_end(from_end, h / 2.0, 0.0),
            Self::Wave => {
                let amp = 0.065 * h;
                let radius = (h / 2.0 - amp).max(1.0);
                if from_end < radius {
                    return round_end(from_end, radius, amp);
                }
                let u = (x - radius) / (w - 2.0 * radius).max(1.0);
                let envelope = smoothstep(0.0, 0.12, u) * smoothstep(0.0, 0.12, 1.0 - u);
                let waves = (w / 170.0).round().max(2.0);
                amp - amp * (2.0 * core::f64::consts::PI * waves * u).sin() * envelope
            }
            Self::Cloud => {
                let base = 0.16 * h;
                let radius = (h - base) / 2.0;
                if from_end < radius {
                    return round_end(from_end, radius, base);
                }
                let smoothing = 0.10 * h;
                let mut y = base;
                for (bx, br, peak) in [(0.15, 0.58, 0.0), (0.47, 0.75, 0.05), (0.77, 0.56, 0.07)] {
                    let r = br * h;
                    let cy = peak * h + r;
                    let reach = (r * r - (cy - base) * (cy - base)).max(0.0).sqrt() + smoothing + 2.0;
                    let (lower, upper) = (radius + reach, w - radius - reach);
                    let cx = if upper > lower { (bx * w).clamp(lower, upper) } else { w / 2.0 };
                    let dx = x - cx;
                    if dx.abs() >= r {
                        continue;
                    }
                    let arc = cy - (r * r - dx * dx).sqrt();
                    let k = (smoothing - (y - arc).abs()).max(0.0) / smoothing;
                    y = y.min(arc) - k * k * smoothing / 4.0;
                }
                y
            }
        }
    }

    /// iOS `GlassEdge.rise`: the edge's lowest point on `from..=to` (1 pt steps), how far it rises
    /// above that anywhere, and over the middle half.
    fn rise(self, w: f64, h: f64, from: f64, to: f64) -> (f64, f64, f64) {
        let quarter = (to - from) / 4.0;
        let (mut low, mut high, mut middle) = (f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY);
        let mut x = from;
        loop {
            let at = x.min(to);
            let y = self.top(w, h, at);
            low = low.max(y);
            high = high.min(y);
            if at >= from + quarter && at <= to - quarter {
                middle = middle.min(y);
            }
            if x >= to {
                break;
            }
            x += 1.0;
        }
        (low, low - high, (low - middle).max(0.0))
    }
}

/// One picture of a cat (iOS `CatSprite`; fractions of its canvas, origin top left).
pub(crate) struct CatArt {
    pose: u8,
    style: u16,
    /// Canvas in points at scale 1.
    size: (f64, f64),
    anchor: (f64, f64),
    /// Opaque part: x, y, w, h.
    bounds: [f64; 4],
    /// Where the body is cut flat on the anchor row; empty (0, 0) for a whole cat.
    cut: (f64, f64),
    /// Paws over the edge: centre x, half width, depth below the anchor row.
    paws: &'static [(f64, f64, f64)],
}

impl CatArt {
    fn behind_bar(&self) -> bool {
        self.cut.1 > self.cut.0
    }

    /// What of the cat meets the edge: the cut, or a whole cat's opaque width.
    fn footing(&self) -> (f64, f64) {
        if self.behind_bar() { self.cut } else { (self.bounds[0], self.bounds[0] + self.bounds[2]) }
    }

    /// The arrangement the iOS capture shows (`-catDay 1`: `mimimoLounge`): 米米莫 lounging at the
    /// left end, 莫莫 peeking at the right end, in the skin's art.
    fn seated(who: u8, art: &str) -> Self {
        let pose = if who == 0 { CAT_POSE_LOAF } else { CAT_POSE_PEEK };
        match art {
            "pixel" => {
                // CandidateRegionLayout.pixelCat: one sprite for every pose, standing on the edge.
                let top = if who == 0 { 1.0 } else { 2.0 };
                Self {
                    pose,
                    style: CAT_STYLE_PIXEL,
                    size: (30.0, 30.0),
                    anchor: (0.5, 1.0),
                    bounds: [2.0 / 28.0, top / 28.0, 25.0 / 28.0, (28.0 - top) / 28.0],
                    cut: (0.0, 0.0),
                    paws: &[],
                }
            }
            "centenary" => {
                // CentenaryCatArt.seated: lounge -> doze, peek -> idle (alpha bounds of the @3x art).
                let w = if who == 0 { 108.0 / 192.0 } else { 134.0 / 192.0 };
                Self {
                    pose,
                    style: CAT_STYLE_CENTENARY,
                    size: (64.0, 64.0),
                    anchor: (0.5, 0.90),
                    bounds: [(1.0 - w) / 2.0, 19.0 / 192.0, w, 154.0 / 192.0],
                    cut: (0.0, 0.0),
                    paws: &[],
                }
            }
            // Sculpted, and classic art perched (iOS seats classic with the sculpted sprites):
            // CatSpriteData.swift `mimimo_edge_lounge` / `momo_edge_peek`.
            _ if who == 0 => Self {
                pose,
                style: CAT_STYLE_SCULPTED,
                size: (112.0, 72.0),
                anchor: (0.5, 0.84),
                bounds: [0.0595, 0.088, 0.884, 0.8472],
                cut: (0.1161, 0.881),
                paws: &[(0.2173, 0.0625, 0.0093), (0.4286, 0.0595, 0.0972)],
            },
            _ => Self {
                pose,
                style: CAT_STYLE_SCULPTED,
                size: (64.0, 64.0),
                anchor: (0.5, 0.84),
                bounds: [0.0938, 0.0885, 0.8124, 0.8125],
                cut: (0.2031, 0.8177),
                paws: &[(0.3151, 0.112, 0.0573), (0.7083, 0.1094, 0.0573)],
            },
        }
    }
}

/// The opaque part of the art a `CAT` op draws (x, y, w, h as fractions of its canvas, the [`cat_aspect`] box), from
/// the @3x PNGs the hosts draw (`HOSTS.md` §3.1 art table). The sculpted ones are iOS `CatSpriteData`'s `bounds`, which
/// `Meowpuut/scripts/render_cats.py` takes at alpha over 24/255 (`VISIBLE`): each edge up to 0.0052 of the canvas
/// inside the alpha over 8/255 box (`mimimo_edge_lounge`'s top 0.088 against 0.0833), under 1 pt on the bar. Pixel is iOS
/// `CandidateRegionLayout.pixelCat`; classic and centenary are alpha over 8/255 in `classic_*@3x` (199 x 189, 197 x 216)
/// and `*_centenary_idle@3x` (192 x 192).
fn opaque_part(who: u8, pose: u8, style: u16) -> [f64; 4] {
    match (style, who) {
        (CAT_STYLE_PIXEL, 0) => [2.0 / 28.0, 1.0 / 28.0, 25.0 / 28.0, 27.0 / 28.0],
        (CAT_STYLE_PIXEL, _) => [2.0 / 28.0, 2.0 / 28.0, 25.0 / 28.0, 26.0 / 28.0],
        (CAT_STYLE_CLASSIC, 0) => [0.0, 16.0 / 216.0, 191.0 / 197.0, 200.0 / 216.0],
        (CAT_STYLE_CLASSIC, _) => [1.0 / 199.0, 1.0 / 189.0, 189.0 / 199.0, 177.0 / 189.0],
        // Every centenary pose but doze and cheer draws `idle`; doze and cheer are never seated whole.
        (CAT_STYLE_CENTENARY, 0) => [37.0 / 192.0, 19.0 / 192.0, 118.0 / 192.0, 154.0 / 192.0],
        (CAT_STYLE_CENTENARY, _) => [29.0 / 192.0, 19.0 / 192.0, 134.0 / 192.0, 154.0 / 192.0],
        // Sculpted: `edge_lounge`, `edge_rest`, `edge_peek` by pose.
        (_, 0) => match pose {
            CAT_POSE_LOAF => [0.0595, 0.088, 0.884, 0.8472],
            CAT_POSE_SIT => [0.1019, 0.0875, 0.7916, 0.7958],
            _ => [0.0833, 0.0885, 0.8334, 0.8021],
        },
        (_, _) => match pose {
            CAT_POSE_LOAF => [0.0536, 0.0972, 0.8899, 0.8519],
            CAT_POSE_SIT => [0.1204, 0.0833, 0.7592, 0.8],
            _ => [0.0938, 0.0885, 0.8124, 0.8125],
        },
    }
}

/// A `CAT` op's seat: x, y, w, h in points. The op carries its centre and height; the host draws the art
/// [`cat_aspect`] wide about that centre ([`Self::canvas`]).
pub(crate) struct CatDraw {
    who: u8,
    pose: u8,
    style: u16,
    pub(crate) frame: [f64; 4],
}

impl CatDraw {
    pub(crate) fn emit(&self, enc: &mut Encoder) {
        let [x, y, w, h] = self.frame;
        enc.cat(self.who, self.pose, cat_flags(self.style, false), (x + w / 2.0) as f32, (y + h / 2.0) as f32, h as f32, 0.0);
    }

    /// The canvas the host draws: the seat's centre and height, the art's own width.
    pub(crate) fn canvas(&self) -> [f64; 4] {
        let [x, y, w, h] = self.frame;
        let cw = h * f64::from(cat_aspect(self.who, self.pose, cat_flags(self.style, false)));
        [x + w / 2.0 - cw / 2.0, y, cw, h]
    }

    /// What of the picture is opaque, in points.
    pub(crate) fn opaque(&self) -> [f64; 4] {
        let [x, y, w, h] = self.canvas();
        let [ox, oy, ow, oh] = opaque_part(self.who, self.pose, self.style);
        [x + ox * w, y + oy * h, ow * w, oh * h]
    }

    /// The rows `from..to` of the canvas (`PUSH CLIP CAT POP`); the bare `CAT` when that is all of it, nothing when none.
    pub(crate) fn emit_rows(&self, enc: &mut Encoder, from: f64, to: f64) {
        let [x, y, w, h] = self.canvas();
        let (top, bottom) = (from.max(y - 1.0), to.min(y + h + 1.0));
        if top >= bottom {
            return;
        }
        if top <= y && bottom >= y + h {
            self.emit(enc);
            return;
        }
        enc.push();
        enc.clip((x - 1.0) as f32, top as f32, (w + 2.0) as f32, (bottom - top) as f32);
        self.emit(enc);
        enc.pop();
    }
}

/// A theme's own size and sideways shift for its cats (`cats: … scale 0.65..1.40 offset ±0.25`), the Android host's
/// `CatTweak` (CatStage.kt). `offset_x` is a fraction of the glass's width, + to the right. Both act on the seat itself,
/// so the picture, the paws and the frame the host reads for the pet target ([`built_cats`]) move together, on every
/// seat Core draws a cat on the bar's side of the view: perched ([`place_perched`]), a layout's own and a free one
/// ([`emit_cats`]). Edge seating has none (the parser drops it, and both apps hide the two sliders for it): an edge cat
/// is drawn round the glass's end, half under it, so a shift would part him from the end he peeks round and a size from
/// the glass's height he is cut to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CatTweak {
    pub(crate) scale: f32,
    pub(crate) offset_x: f32,
}

impl CatTweak {
    pub(crate) const NONE: Self = Self { scale: 1.0, offset_x: 0.0 };
    pub(crate) const SCALE: core::ops::RangeInclusive<f32> = 0.65..=1.40;
    pub(crate) const OFFSET_X: core::ops::RangeInclusive<f32> = -0.25..=0.25;

    /// A whole cat's seat (a layout's own) scaled about its centre; with scale 1 the frame as it was, to the bit.
    fn scaled(self, frame: [f64; 4]) -> [f64; 4] {
        if self.scale == 1.0 {
            return frame;
        }
        let [x, y, w, h] = frame;
        let (sw, sh) = (w * f64::from(self.scale), h * f64::from(self.scale));
        [x + w / 2.0 - sw / 2.0, y + h / 2.0 - sh / 2.0, sw, sh]
    }

    /// A whole cat's seat (a layout's own or a free one) moved `offset_x` of the glass's width, held inside the view.
    /// Where that is not [`Occupied::legal`] or not 4 units apart from the other cat, the nearest place back toward
    /// the seat in [`find_seat`]'s 4 pt steps is taken, and the seat as found when none is; with no shift the seat as it
    /// was, to the bit.
    fn shifted(self, frame: [f64; 4], layout: &LayoutState, occupied: &Occupied, other: Option<[f64; 4]>, unit: f64) -> [f64; 4] {
        if self.offset_x == 0.0 {
            return frame;
        }
        let [x, y, w, h] = frame;
        let target = (x + f64::from(self.offset_x) * f64::from(layout.bar_w)).clamp(0.0, (f64::from(layout.view_w) - w).max(0.0));
        let back = if target > x { -4.0 } else { 4.0 };
        let mut at = target;
        while (at - x) * (target - x) > 0.0 {
            let moved = [at, y, w, h];
            if occupied.legal(moved) && other.map_or(true, |o| apart_frames(o, moved, unit)) {
                return moved;
            }
            at += back;
        }
        frame
    }
}

/// Which rule seated a cat Core drew ([`BuiltCat::seat`], `MKDBuiltCat.seat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CatSeat {
    /// The theme's perched arrangement on the glass's top edge ([`place_perched`]).
    Perched = 1,
    /// Edge seating ([`EdgeCats`]): 米米莫 under the glass's left end, 莫莫 at its right end.
    Edge = 2,
    /// A seat of the layout's own (`cat X: place | anchor`).
    Layout = 3,
    /// A free seat ([`find_seat`]): the arrangement did not fit or sat over a key or cell.
    Free = 4,
}

/// One cat the list last built on this thread drew ([`built_cats`]), in the list's own space: keyboard points from the
/// view's top left, the space of `LayoutState` (`MKDLayoutState`, `MLY1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuiltCat {
    pub seat: CatSeat,
    /// The canvas the cat's `CAT` op draws (x, y, w, h: its centre and height, [`cat_aspect`] wide), turned `rot`
    /// radians clockwise about its centre.
    pub frame: [f32; 4],
    pub rot: f32,
    /// What of the cat shows, as an upright box: the opaque part of the picture, cut where the glass covers it (a
    /// perched cat down to the glass's edge under it, its paws resting on that edge taking no tap; the edge 米米莫 down
    /// to the glass's band). The edge 莫莫 is cut at the band too: his lower half lies over the bar's end, where the
    /// cells and the chevron under his chin take the taps. A free seat's whole canvas; a turned seat's turned frame. A
    /// host's pet target and accessibility frame start from this.
    pub shown: [f32; 4],
}

impl BuiltCat {
    fn new(seat: CatSeat, frame: [f64; 4], rot: f32, shown: [f64; 4]) -> Self {
        Self { seat, frame: frame.map(|v| v as f32), rot, shown: shown.map(|v| v as f32) }
    }
}

thread_local! {
    /// The cats the list last built on this thread drew, 米米莫 then 莫莫 ([`built_cats`]).
    static BUILT_CATS: core::cell::Cell<[Option<BuiltCat>; 2]> = const { core::cell::Cell::new([None, None]) };
}

/// The cats the list last built on the calling thread drew (index 0 米米莫, 1 莫莫; `None`: not drawn), exactly the
/// frames its `CAT` ops draw: the one source a host's pet targets and accessibility frames are read from, never seats
/// it works out again. Read right after the build, on its thread, when the build's input changed (not per frame).
#[must_use]
pub fn built_cats() -> [Option<BuiltCat>; 2] {
    BUILT_CATS.with(core::cell::Cell::get)
}

/// A new list is being built: it has drawn no cat yet.
pub(crate) fn forget_built_cats() {
    BUILT_CATS.with(|c| c.set([None, None]));
}

fn record_cat(who: u8, cat: BuiltCat) {
    BUILT_CATS.with(|c| {
        let mut cats = c.get();
        cats[usize::from(who)] = Some(cat);
        c.set(cats);
    });
}

/// The upright bounds of `frame` turned `rot` radians about its centre.
fn turned_bounds([x, y, w, h]: [f64; 4], rot: f32) -> [f64; 4] {
    if rot == 0.0 {
        return [x, y, w, h];
    }
    let (s, c) = f64::from(rot).sin_cos();
    let (tw, th) = (w * c.abs() + h * s.abs(), w * s.abs() + h * c.abs());
    [x + w / 2.0 - tw / 2.0, y + h / 2.0 - th / 2.0, tw, th]
}

/// Two whole cats' frames keep 4 units between them across (the perched rule, [`apart`]), or do not share a row.
fn apart_frames(a: [f64; 4], b: [f64; 4], unit: f64) -> bool {
    !overlaps([a[0] - 4.0 * unit, a[1], a[2] + 8.0 * unit, a[3]], b)
}

/// iOS `CatArrangement.place` for one cat alone on its side: scaled to the room above the glass,
/// slid inward from the round end until its footing finds a level stretch. `None` when it does not fit.
///
/// `tweak` (Android `CatSeats.seat`): whether the bar has room for cats at all is asked before the theme's size, so
/// a theme that asks for small cats gets them; larger stops at the room above the glass, because a keyboard draws
/// nothing above its own top edge. The shift moves where the search starts, held between the two ends' own starts,
/// so a cat already at its end stays there. With [`CatTweak::NONE`] every sum is the untweaked one to the bit.
pub(crate) fn place_perched(art: &CatArt, left_side: bool, glass: [f64; 4], edge: CatEdge, unit: f64, smallest: f64, tweak: CatTweak) -> Option<(f64, [f64; 4], f64)> {
    let [gx, gy, gw, gh] = glass;
    let room = gy - 1.5;
    let room_scale = room / ((art.anchor.1 - art.bounds[1]) * art.size.1);
    let fit = room_scale.min(1.0);
    if fit < smallest {
        return None;
    }
    let scale = (fit * f64::from(tweak.scale)).min(room_scale);
    let (w, h) = (art.size.0 * scale, art.size.1 * scale);
    let (f0, f1) = art.footing();
    let span = (f1 - f0) * art.size.0 * scale;
    let (corner_reach, hidden_side, hidden_face) = (4.0 * unit, 4.0 * unit, 1.5 * unit);
    let radius = edge.end_radius(gh);
    let reach = (gw - radius + corner_reach - span) - (radius - corner_reach);
    let shift = f64::from(tweak.offset_x) * gw;
    let shift = if left_side { shift.clamp(reach.min(0.0), reach.max(0.0)) } else { shift.clamp((-reach).min(0.0), (-reach).max(0.0)) };
    let limit = gw * 0.3;
    let mut slide = 0.0;
    loop {
        let left = if left_side { radius - corner_reach + shift + slide } else { gw - radius + corner_reach + shift - slide - span };
        let (low, most, middle) = edge.rise(gw, gh, left, left + span);
        let level = most <= if art.behind_bar() { hidden_side } else { hidden_face } && middle <= hidden_face;
        let x = gx + left - f0 * w;
        let paws_rest = art.paws.iter().all(|&(px, half, _)| {
            let (centre, half) = (x - gx + px * w, half * w);
            let (u_low, u_most, _) = edge.rise(gw, gh, centre - half, centre + half);
            low - (u_low - u_most) <= hidden_face
        });
        if level && paws_rest {
            let anchor_y = gy + low;
            return Some((anchor_y, [x, anchor_y - art.anchor.1 * h, w, h], most));
        }
        slide += 2.0 * unit;
        if slide > limit {
            return None;
        }
    }
}

/// What a cat must keep clear: the keys' and candidate cells' hit regions (E-LAY-014), and the view's edge.
pub(crate) struct Occupied {
    view: (f64, f64),
    /// Keys and seats already taken.
    rects: Vec<[f64; 4]>,
    /// Candidate cells (turned frames).
    cells: Vec<[f64; 4]>,
}

fn overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

impl Occupied {
    pub(crate) fn of(layout: &LayoutState) -> Self {
        let keys = layout.keys.iter().map(|k| [k.x, k.y, k.w, k.h]);
        // A turned cell takes the room of its turned frame.
        let cells = layout.candidates.iter().enumerate().map(|(i, c)| {
            let a = layout.candidate_angle.get(i).copied().unwrap_or(0.0);
            if a == 0.0 {
                return [c.x, c.y, c.w, c.h];
            }
            let (s, co) = a.sin_cos();
            let (w, h) = (c.w * co.abs() + c.h * s.abs(), c.w * s.abs() + c.h * co.abs());
            [c.x + c.w / 2.0 - w / 2.0, c.y + c.h / 2.0 - h / 2.0, w, h]
        });
        Self { view: (f64::from(layout.view_w), f64::from(layout.view_h)), rects: keys.map(|r| r.map(f64::from)).collect(), cells: cells.map(|r| r.map(f64::from)).collect() }
    }

    /// Inside the view and over no key or cell.
    pub(crate) fn legal(&self, frame: [f64; 4]) -> bool {
        let [x, y, w, h] = frame;
        x >= 0.0 && y >= 0.0 && x + w <= self.view.0 && y + h <= self.view.1 && !self.rects.iter().chain(&self.cells).any(|&r| overlaps(frame, r))
    }

    /// [`Self::legal`] for an edge cat whose part below `cut_y` lies on the glass's band (米米莫 under it, 莫莫 over the
    /// bar's end): the candidate cells are judged against the part above it (cells there are the design), the keys and
    /// seats against the whole box.
    pub(crate) fn legal_above(&self, frame: [f64; 4], cut_y: f64) -> bool {
        let [x, y, w, h] = frame;
        // A cell's top edge is the glass's rim to within float noise: half a point of slack, not a hit.
        let shown = [x, y, w, h.min(cut_y - y) - 0.5];
        x >= 0.0 && y >= 0.0 && x + w <= self.view.0 && y + h <= self.view.1 && !self.rects.iter().any(|&r| overlaps(frame, r)) && (shown[3] <= 0.0 || !self.cells.iter().any(|&r| overlaps(shown, r)))
    }

    /// Takes the seat: what follows must keep clear of it too.
    pub(crate) fn claim(&mut self, frame: [f64; 4]) {
        self.rects.push(frame);
    }
}

/// A seat for a cat of `size` (w, h) that is legal, by preference: above the bar's start, above its end, beside it,
/// the view's top corners, and last the first free spot of a 4 pt scan of the view (so a seat exists whenever any
/// free rectangle of that size does). Smaller cats (70 %, 50 %, never under 24 pt tall) are tried when none fits.
pub(crate) fn find_seat(layout: &LayoutState, occupied: &Occupied, size: (f64, f64), left_side: bool) -> Option<[f64; 4]> {
    let (bx, by, bw) = (f64::from(layout.bar_x), f64::from(layout.bar_y), f64::from(layout.bar_w));
    for k in [1.0, 0.7, 0.5] {
        let (w, h) = (size.0 * k, size.1 * k);
        if h < 24.0 && k < 1.0 {
            break;
        }
        let (vw, vh) = occupied.view;
        let start = [bx, by - h, w, h];
        let end = [bx + bw - w, by - h, w, h];
        let beside_left = [bx - w, by, w, h];
        let beside_right = [bx + bw, by, w, h];
        let corners = [[0.0, 0.0, w, h], [vw - w, 0.0, w, h]];
        let mut tries = if left_side { vec![start, end, beside_left, beside_right] } else { vec![end, start, beside_right, beside_left] };
        tries.extend(if left_side { corners } else { [corners[1], corners[0]] });
        if let Some(&seat) = tries.iter().find(|&&f| occupied.legal(f)) {
            return Some(seat);
        }
        let (mut y, step) = (0.0, 4.0);
        while y + h <= vh {
            let mut x = if left_side { 0.0 } else { vw - w };
            while x >= 0.0 && x + w <= vw {
                if occupied.legal([x, y, w, h]) {
                    return Some([x, y, w, h]);
                }
                x += if left_side { step } else { -step };
            }
            y += step;
        }
    }
    None
}

/// 米米莫 and 莫莫 on the overlay: the layout's own seats when it gave them, else the theme's arrangement; a seat
/// that is not legal (over a key or cell, outside the view) or an arrangement that does not fit moves the cat to
/// the nearest [`find_seat`] instead of hiding it. A cat with no legal seat at all is left out and counted in
/// `over_budget`. Returns whether the theme's `edges` tail and right cat were replaced.
pub(crate) fn emit_cats(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState) {
    // A solved page with no cats (MLY1 says so) draws none, whatever the theme's seating.
    if layout.cats_hidden() {
        return;
    }
    let seating = tm.cat_seating.as_str();
    let wanted = layout.cats_wanted();
    let left_at_edge = edge_left_ok(tm, layout);
    let mut occupied = Occupied::of(layout);
    if left_at_edge {
        // All of him is his, his covered half too: the strip left of the glass and the rounded end's corners show.
        occupied.claim(EdgeCats::of(tm, layout).left.opaque());
    }
    let s = (f64::from(layout.bar_thickness()) / 46.0).max(0.5);
    // A whole cat (a seat of the layout's own or a free one) in the theme's art; auto, sculpted and sakura are Core's
    // sculpted clay peek, as at the edges and perched (HOSTS.md).
    let (style, pose) = match tm.cat_art.as_str() {
        "classic" => (CAT_STYLE_CLASSIC, CAT_POSE_SIT),
        "pixel" => (CAT_STYLE_PIXEL, CAT_POSE_SIT),
        "centenary" => (CAT_STYLE_CENTENARY, CAT_POSE_SIT),
        _ => (CAT_STYLE_SCULPTED, CAT_POSE_PEEK),
    };
    let whole = |who: u8, frame: [f64; 4]| CatDraw { who, pose, style, frame };
    // The seat is the canvas the host draws ([`cat_aspect`] wide), so it is judged and recorded as drawn. The classic
    // ratios are `cat_aspect`'s, written in f64 as the classic seats were always found.
    let aspect = |who: u8| match style {
        CAT_STYLE_CLASSIC if who == 0 => 0.9135,
        CAT_STYLE_CLASSIC => 1.0543,
        _ => f64::from(cat_aspect(who, pose, cat_flags(style, false))),
    };
    let size = |who: u8| {
        let h = if who == 0 { 62.0 * s } else { 54.0 * s };
        (h * aspect(who), h)
    };
    // The theme's size and shift act on a whole cat's seat too, found at the tweaked size, so it is legal as drawn.
    let tweak = tm.cat_tweak;
    let mut seated: [Option<[f64; 4]>; 2] = [None, None];
    // 1. Seats the layout resolved.
    let mut placed = [false; 2];
    for (who, seat) in (0u8..).zip(&layout.cats) {
        let Some(p) = seat else { continue };
        // A seat with no height is no seat: its overlap test would never fail.
        if !(p.size > 0.0 && p.size.is_finite()) {
            continue;
        }
        let (h, w) = (f64::from(p.size), f64::from(p.size) * size(who).0 / size(who).1);
        let frame = tweak.scaled([f64::from(p.cx) - w / 2.0, f64::from(p.cy) - h / 2.0, w, h]);
        let frame = if occupied.legal(frame) { Some(frame) } else { find_seat(layout, &occupied, (frame[2], frame[3]), who == 0) };
        match frame.map(|f| tweak.shifted(f, layout, &occupied, seated[usize::from(1 - who)], s)) {
            Some(f) => {
                occupied.claim(f);
                let d = whole(who, f);
                enc.cat(d.who, d.pose, cat_flags(d.style, false), (f[0] + f[2] / 2.0) as f32, (f[1] + f[3] / 2.0) as f32, f[3] as f32, p.rot);
                record_cat(who, BuiltCat::new(CatSeat::Layout, f, p.rot, turned_bounds(f, p.rot)));
                seated[usize::from(who)] = Some(f);
                placed[usize::from(who)] = true;
            }
            None => enc.dropped_ops = enc.dropped_ops.saturating_add(1),
        }
    }
    if placed == [true, true] {
        return;
    }
    // 2. The theme's arrangement for the cats the layout did not seat.
    match seating {
        // One cat seated by a rule: the other has no arrangement to belong to and takes a free seat below.
        "perched" if placed[0] || placed[1] => {}
        "perched" => {
            // iOS shows no cats when the arrangement does not fit a bar that is a strip; only a bar that is not
            // one (a column, a float panel) has no strip to perch on, so its cats take a free seat instead.
            let strip = layout.bar_w >= 3.0 * layout.bar_h;
            if emit_perched_cats(enc, tm, layout, &mut occupied) || strip && !perched_blocked(tm, layout, &occupied) {
                return;
            }
        }
        "edges" => {
            let e = EdgeCats::of(tm, layout);
            // 米米莫's part under the glass is emitted with the bar; what rises above the glass, his tail and 莫莫 are in
            // front, over a `belowPopup` overlay as every cat is.
            if left_at_edge {
                e.left.emit_rows(enc, f64::NEG_INFINITY, edge_left_split(layout));
            }
            // The tail is judged on its own frame: an illegal 莫莫 seat does not take 米米莫's tail with it.
            if let Some(tail) = e.tail.as_ref().filter(|_| left_at_edge) {
                if occupied.legal(tail.frame) {
                    tail.emit(enc);
                }
            }
            // 莫莫 is judged by what shows of him above the glass's band, as 米米莫 is: his lower half lies over the bar's
            // end, where the row of cells runs on under his chin to the chevron tucked there (iOS and Android
            // `CandidateRegionLayout`), so cells under it are the design. Keys and the view are judged on all of him.
            let right = e.right.opaque();
            let band = band_line(tm, layout);
            let right_ok = wanted[1] && !placed[1] && occupied.legal_above(right, band);
            if right_ok {
                e.right.emit(enc);
                record_cat(1, BuiltCat::new(CatSeat::Edge, e.right.canvas(), 0.0, cut_at(right, band)));
                occupied.claim(right);
                seated[1] = Some(right);
                placed[1] = true;
            }
        }
        _ => return,
    }
    // 3. Whoever has no seat yet and the theme meant to show goes to a free one.
    for who in 0..2u8 {
        if placed[usize::from(who)] || !wanted[usize::from(who)] || (who == 0 && seating == "edges" && left_at_edge) {
            continue;
        }
        let (w, h) = size(who);
        let size = if tweak.scale == 1.0 { (w, h) } else { (w * f64::from(tweak.scale), h * f64::from(tweak.scale)) };
        match find_seat(layout, &occupied, size, who == 0).map(|f| tweak.shifted(f, layout, &occupied, seated[usize::from(1 - who)], s)) {
            Some(f) => {
                occupied.claim(f);
                whole(who, f).emit(enc);
                record_cat(who, BuiltCat::new(CatSeat::Free, f, 0.0, f));
                seated[usize::from(who)] = Some(f);
            }
            None => enc.dropped_ops = enc.dropped_ops.saturating_add(1),
        }
    }
}

/// 米米莫 at the edge (`bar.rs`): what shows of him is his opaque part above where the glass covers him.
pub(crate) fn record_edge_left(tm: &ThemeModel, layout: &LayoutState, cat: &CatDraw) {
    record_cat(0, BuiltCat::new(CatSeat::Edge, cat.canvas(), 0.0, cut_at(cat.opaque(), edge_cut(tm, layout))));
}

/// Where the edge 米米莫 is parted between the bar and the cats in front: the glass's rect top, which no glass
/// shape paints above, on a whole point so the two parts share no pixel row at any whole scale. Below it he is drawn
/// before the glass (`bar.rs`), above it with the cats ([`emit_cats`]).
pub(crate) fn edge_left_split(layout: &LayoutState) -> f64 {
    f64::from(layout.bar_y).floor()
}

/// `box` down to `cut_y` at most.
fn cut_at([x, y, w, h]: [f64; 4], cut_y: f64) -> [f64; 4] {
    [x, y, w, h.min(cut_y - y)]
}

/// Whether 米米莫 sits under the glass at the edge (`edges` seating, no seat of the layout's own for him, nothing of the
/// page in his frame): `bar.rs` draws him there, his tail follows him, and no free seat is searched for him.
pub(crate) fn edge_left_ok(tm: &ThemeModel, layout: &LayoutState) -> bool {
    tm.cat_seating == "edges"
        && layout.cats[0].is_none()
        && layout.cats_wanted()[0]
        && !layout.cats_hidden()
        && Occupied::of(layout).legal_above(EdgeCats::of(tm, layout).left.opaque(), edge_cut(tm, layout))
}

/// Where the glass covers the edge 米米莫: what of him is below this is under it.
fn edge_cut(tm: &ThemeModel, layout: &LayoutState) -> f64 {
    // With no plate painted there is no covered half: all of him shows.
    if !glass_covers(tm, layout) {
        return f64::INFINITY;
    }
    band_line(tm, layout)
}

/// The top of the band the candidates sit in.
fn band_line(tm: &ThemeModel, layout: &LayoutState) -> f64 {
    f64::from(layout.bar_y) + CatEdge::of(tm, layout).band_top() * f64::from(layout.bar_thickness())
}

/// The theme's perched seats on the bar (`None`: that cat does not fit), each the anchor row, the frame its `CAT` op
/// draws (x, y, w, h in points, the canvas of [`CatArt::seated`]) and how far the edge rises under it. These frames,
/// [`CatTweak`] included, are what a host's pet target for a Core-drawn perched cat must cover.
pub(crate) fn perched_seats(tm: &ThemeModel, layout: &LayoutState) -> ([CatArt; 2], [Option<(f64, [f64; 4], f64)>; 2]) {
    let glass = [f64::from(layout.bar_x), f64::from(layout.bar_y), f64::from(layout.bar_w), f64::from(layout.bar_h)];
    let (unit, edge) = (glass[3] / 46.0, CatEdge::of(tm, layout));
    let smallest = if tm.cat_art == "centenary" { 0.40 } else { 0.45 };
    let arts = [CatArt::seated(0, &tm.cat_art), CatArt::seated(1, &tm.cat_art)];
    let seats = [0, 1].map(|who: u8| place_perched(&arts[usize::from(who)], who == 0, glass, edge, unit, smallest, tm.cat_tweak));
    (arts, seats)
}

/// iOS `CatArrangement.place` / Android `CatSeats.apart`: cats on different ends keep 4 units between what shows of
/// them, else the arrangement does not fit (a theme's scale and offset can bring them together). As iOS writes it, one
/// cat's visible box is widened by the 4 units (`insetBy(dx: -4 * unit)`) and the other's is not.
fn apart(arts: &[CatArt; 2], seats: &[Option<(f64, [f64; 4], f64)>; 2], unit: f64) -> bool {
    let visible = |art: &CatArt, [x, y, w, h]: [f64; 4]| [x + art.bounds[0] * w, y + art.bounds[1] * h, art.bounds[2] * w, art.bounds[3] * h];
    match seats {
        [Some((_, a, _)), Some((_, b, _))] => {
            let [x, y, w, h] = visible(&arts[0], *a);
            !overlaps([x - 4.0 * unit, y, w + 8.0 * unit, h], visible(&arts[1], *b))
        }
        _ => true,
    }
}

/// What of a perched cat shows, the box judged against the view, the keys and the cells and the one a host pets: its
/// opaque part, and for a cat behind the glass down to the glass's edge under it (the anchor row; Android
/// `CatPlacement.touch` ends there too). Its paws rest on that edge in front of the glass and take no tap. Not the
/// canvas: a cat sized to the room above the glass has the canvas's clear top past the view's edge (only the opaque
/// part is held 1.5 pt under it), and its part under the glass is clipped away over the candidate cells.
fn perched_shown(art: &CatArt, (anchor_y, frame, _): (f64, [f64; 4], f64)) -> [f64; 4] {
    let [x, y, w, h] = frame;
    let top = y + art.bounds[1] * h;
    let mut bottom = top + art.bounds[3] * h;
    if art.behind_bar() {
        bottom = bottom.min(anchor_y);
    }
    [x + art.bounds[0] * w, top, art.bounds[2] * w, bottom - top]
}

/// The perched arrangement fits the bar but sits over a key or cell (so the cats move), as opposed to not fitting.
fn perched_blocked(tm: &ThemeModel, layout: &LayoutState, occupied: &Occupied) -> bool {
    let wanted = layout.cats_wanted();
    let (arts, seats) = perched_seats(tm, layout);
    if wanted == [true, true] && !apart(&arts, &seats, f64::from(layout.bar_h) / 46.0) {
        return false;
    }
    let seats: Vec<_> = arts.iter().zip(seats).zip(wanted).filter(|&(_, w)| w).map(|((art, seat), _)| (art, seat)).collect();
    seats.iter().all(|(_, seat)| seat.is_some()) && seats.iter().any(|&(art, seat)| seat.is_some_and(|seat| !occupied.legal(perched_shown(art, seat))))
}

/// The theme's perched arrangement; `false` (nothing drawn) when it does not fit the bar or sits over a key or cell.
pub(crate) fn emit_perched_cats(enc: &mut Encoder, tm: &ThemeModel, layout: &LayoutState, occupied: &mut Occupied) -> bool {
    let wanted = layout.cats_wanted();
    let (arts, placed) = perched_seats(tm, layout);
    if wanted == [true, true] && !apart(&arts, &placed, f64::from(layout.bar_h) / 46.0) {
        return false;
    }
    let mut seats = Vec::with_capacity(2);
    for (seat, w) in placed.into_iter().zip(wanted) {
        // iOS shows no cats when the arrangement does not fit the bar; a cat nobody asked for does not count.
        match seat {
            Some(seat) => seats.push(seat),
            None if w => return false,
            None => seats.push((0.0, [0.0; 4], 0.0)),
        }
    }
    if arts.iter().zip(&seats).zip(wanted).any(|((art, &seat), w)| w && !occupied.legal(perched_shown(art, seat))) {
        return false;
    }
    for ((who, art), (&seat, w)) in (0u8..).zip(&arts).zip(seats.iter().zip(wanted)) {
        if w {
            let shown = perched_shown(art, seat);
            occupied.claim(shown);
            record_cat(who, BuiltCat::new(CatSeat::Perched, seat.1, 0.0, shown));
        }
    }
    let shadows = layout.effects_tier >= 2 && !layout.opaque && !layout.high_contrast;
    for ((who, art), &(anchor_y, frame, most)) in (0u8..).zip(&arts).zip(&seats) {
        if !wanted[usize::from(who)] {
            continue;
        }
        let draw = CatDraw { who, pose: art.pose, style: art.style, frame };
        if !art.behind_bar() {
            draw.emit(enc);
            continue;
        }
        // The body shows only above the glass; its flat cut sits on the anchor row.
        let [x, y, w, _] = frame;
        enc.push();
        enc.clip((x - 1.0) as f32, (y - 1.0) as f32, (w + 2.0) as f32, (anchor_y - most - y + 1.0) as f32);
        draw.emit(enc);
        enc.pop();
        if shadows {
            // Where a paw rests on the glass (CatLayersView pawShadows).
            let a = if layout.dark { 0.5 } else { 0.26 };
            for &(px, half, depth) in art.paws {
                let sw = 2.0 * half * w * 1.25;
                let (sx, sy) = (x + px * w - sw / 2.0, anchor_y + depth * frame[3] - 2.2);
                let c = 0x2E1C_1700 | ((a * 255.0_f64).round() as u32);
                let stops = [GradStop { color: c, t: 0.0 }, GradStop { color: c & 0xFFFF_FF00, t: 1.0 }];
                let (sx, sy, sw) = (sx as f32, sy as f32, sw as f32);
                enc.grad_radial(sx, sy, sw, 5.5, 0.0, (sx + sw / 2.0, sy + 2.75), (sw / 2.0, 2.75), ShapeKind::Rect, &stops);
            }
        }
    }
    // The paws again, in front of the glass, after every body (iOS `pawOutlines`).
    for ((who, art), &(anchor_y, frame, _)) in (0u8..).zip(&arts).zip(&seats) {
        if !wanted[usize::from(who)] {
            continue;
        }
        let [x, _, w, h] = frame;
        for &(px, half, depth) in art.paws {
            let pw = 2.0 * half * w + 0.8;
            let bottom = anchor_y + depth * h + 0.4;
            let ph = (2.0 * depth * h).max(0.7 * pw) + 0.4;
            enc.push();
            enc.clip((x + px * w - pw / 2.0) as f32, (bottom - ph) as f32, pw as f32, ph as f32);
            CatDraw { who, pose: art.pose, style: art.style, frame }.emit(enc);
            enc.pop();
        }
    }
    true
}

/// iOS `BarFrame` edge seating: 米米莫 large at the left end (under the glass) with his tail along
/// its lower edge, 莫莫 at the right end; frames from the bar's top and unit, not from the seats. The frames are
/// `BarFrame`'s seats (the chevron is placed from 莫莫's); each art is drawn about their centres at its own width
/// ([`CatDraw::canvas`]) and judged by its opaque part ([`CatDraw::opaque`]).
pub(crate) struct EdgeCats {
    pub(crate) left: CatDraw,
    /// Only the classic art has a tail.
    pub(crate) tail: Option<CatDraw>,
    pub(crate) right: CatDraw,
}

impl EdgeCats {
    pub(crate) fn of(tm: &ThemeModel, layout: &LayoutState) -> Self {
        let (top, gh, vw) = (f64::from(layout.bar_y), f64::from(layout.bar_thickness()), f64::from(layout.view_w));
        let s = gh / 46.0;
        let rim_y = CatEdge::of(tm, layout).band_top() * gh;
        let (style, pose) = match tm.cat_art.as_str() {
            "classic" => (CAT_STYLE_CLASSIC, CAT_POSE_SIT),
            "pixel" => (CAT_STYLE_PIXEL, CAT_POSE_PEEK),
            "centenary" => (CAT_STYLE_CENTENARY, CAT_POSE_SIT),
            _ => (CAT_STYLE_SCULPTED, CAT_POSE_PEEK),
        };
        let right_h = 54.0 * s;
        let right_w = right_h * 1.0543;
        let left_h = right_h + 8.0 * s;
        let left = [2.0 * s, top + rim_y - left_h * 0.538, left_h * 0.9135, left_h];
        let tail_h = 28.0 * s;
        Self {
            left: CatDraw { who: 0, pose, style, frame: left },
            tail: (style == CAT_STYLE_CLASSIC).then(|| CatDraw {
                who: 0,
                pose: CAT_POSE_SIT,
                style: CAT_STYLE_TAIL,
                frame: [left[0] + 3.0 * s, top + gh + s - tail_h, tail_h * 4.02, tail_h],
            }),
            right: CatDraw { who: 1, pose, style, frame: [vw - 4.0 * s - right_w, top + rim_y - s - right_h * 0.5, right_w, right_h] },
        }
    }
}

#[cfg(test)]
mod seat_tests {
    use super::*;

    fn cell(x: f32, y: f32, w: f32, h: f32) -> CandidateItem {
        CandidateItem { text: "字".into(), x, y, w, h, selected: false, secondary: false }
    }

    fn column_layout() -> LayoutState {
        // A 402 x 297 view whose candidate bar is a column down the left side, cells filling it.
        LayoutState {
            view_w: 402.0,
            view_h: 297.0,
            bar_x: 0.0,
            bar_y: 0.0,
            bar_w: 60.0,
            bar_h: 297.0,
            candidates: (0..6).map(|i| cell(0.0, 49.0 * i as f32, 60.0, 49.0)).collect(),
            keys: vec![KeyMetric {
                id: "a".into(),
                label: "a".into(),
                hint: String::new(),
                pinyin_hint: String::new(),
                x: 70.0,
                y: 100.0,
                w: 320.0,
                h: 190.0,
                corner_radius: 8.0,
                row: 0,
                col: 0,
                role: KeyRole::Character,
                icon_id: 0,
                has_menu_dot: false,
                dimmed: false,
                label_pt: 0.0,
            }],
            ..LayoutState::default()
        }
    }

    #[test]
    fn a_seat_is_inside_the_view_and_over_no_key_or_cell() {
        let layout = column_layout();
        let occ = Occupied::of(&layout);
        assert!(!occ.legal([10.0, 10.0, 40.0, 40.0]), "over a candidate cell");
        assert!(!occ.legal([100.0, 120.0, 40.0, 40.0]), "over a key");
        assert!(!occ.legal([380.0, 0.0, 40.0, 40.0]), "past the view's edge");
        assert!(occ.legal([100.0, 10.0, 40.0, 40.0]), "free space above the keys");
        for who in [true, false] {
            let seat = find_seat(&layout, &occ, (60.0, 55.0), who).expect("a column bar still leaves room");
            assert!(occ.legal(seat), "{seat:?}");
        }
    }

    #[test]
    fn the_second_cat_keeps_clear_of_the_first() {
        let layout = column_layout();
        let mut occ = Occupied::of(&layout);
        let first = find_seat(&layout, &occ, (60.0, 55.0), true).expect("seat");
        occ.claim(first);
        let second = find_seat(&layout, &occ, (60.0, 55.0), false).expect("seat");
        assert!(!overlaps(first, second));
    }

    #[test]
    fn a_view_with_no_free_rectangle_leaves_no_seat() {
        let mut layout = column_layout();
        layout.keys[0] = KeyMetric { x: 0.0, y: 0.0, w: 402.0, h: 297.0, ..layout.keys[0].clone() };
        assert_eq!(find_seat(&layout, &Occupied::of(&layout), (60.0, 55.0), true), None);
    }

    #[test]
    fn layout_seats_are_drawn_and_an_illegal_one_moves_to_a_legal_seat() {
        let mut layout = column_layout();
        layout.cats = [Some(CatPlace { cx: 30.0, cy: 30.0, size: 50.0, rot: 0.0 }), Some(CatPlace { cx: 200.0, cy: 30.0, size: 50.0, rot: 0.0 })];
        let tm = ThemeModel::default();
        let mut enc = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
        emit_cats(&mut enc, &tm, &layout);
        let bytes = enc.finish();
        let mut cats = Vec::new();
        let mut at = HEADER_LEN;
        while at < bytes.len() {
            if bytes[at] == OP_CAT {
                let f = |o: usize| f32::from_le_bytes(bytes[at + o..at + o + 4].try_into().expect("4 bytes"));
                cats.push((f(8), f(12), f(16)));
            }
            at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
        }
        assert_eq!(cats.len(), 2);
        let occ = Occupied::of(&layout);
        // The default art is the sculpted peek, drawn as wide as it is tall.
        for (&(cx, cy, h), ratio) in cats.iter().zip([1.0, 1.0]) {
            let w = f64::from(h) * ratio;
            assert!(occ.legal([f64::from(cx) - w / 2.0, f64::from(cy) - f64::from(h) / 2.0, w, f64::from(h)]), "{cats:?}");
        }
        assert_eq!(cats[1].0, 200.0, "the legal seat is kept");
        assert_ne!(cats[0].0, 30.0, "the one over a cell moved: {cats:?}");
    }
    fn cat_whos(layout: &LayoutState, tm: &ThemeModel) -> Vec<u8> {
        let mut enc = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
        emit_cats(&mut enc, tm, layout);
        let bytes = enc.finish();
        let (mut at, mut whos) = (HEADER_LEN, Vec::new());
        while at < bytes.len() {
            if bytes[at] == OP_CAT {
                whos.push(bytes[at + 4]);
            }
            at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
        }
        whos
    }

    #[test]
    fn one_cat_seated_by_a_rule_leaves_the_other_a_free_seat_under_perched() {
        let mut layout = column_layout();
        layout.cats = [None, Some(CatPlace { cx: 200.0, cy: 30.0, size: 50.0, rot: 0.0 })];
        let tm = ThemeModel { cat_seating: "perched".into(), ..ThemeModel::default() };
        let mut whos = cat_whos(&layout, &tm);
        whos.sort_unstable();
        assert_eq!(whos, [0, 1], "米米莫 is not dropped because 莫莫 was seated by a rule");
    }

    #[test]
    fn an_edge_cat_is_judged_against_the_page_and_a_rule_seat_replaces_it() {
        let tm = ThemeModel { cat_seating: "edges".into(), ..ThemeModel::default() };
        let layout = column_layout();
        assert!(!edge_left_ok(&tm, &layout), "the column's cells sit where the edge cat would");
        let mut seated = column_layout();
        seated.candidates.clear();
        seated.cats[0] = Some(CatPlace { cx: 200.0, cy: 30.0, size: 50.0, rot: 0.0 });
        assert!(!edge_left_ok(&tm, &seated), "a seat of the layout's own takes 米米莫 off the edge");
        let whos = cat_whos(&seated, &tm);
        assert_eq!(whos.iter().filter(|&&w| w == 0).count(), 1, "drawn once, at his seat: {whos:?}");
    }

    #[test]
    fn a_turned_cell_occupies_its_turned_frame() {
        let mut layout = column_layout();
        layout.candidates = vec![cell(100.0, 10.0, 20.0, 100.0)];
        layout.candidate_angle = vec![std::f32::consts::FRAC_PI_2];
        let occ = Occupied::of(&layout);
        assert!(!occ.legal([140.0, 55.0, 15.0, 10.0]), "inside the cell once it is turned a quarter");
    }
    #[test]
    fn the_edge_cat_stands_on_a_standard_bar_whose_cells_sit_over_his_covered_half() {
        let tm = ThemeModel { cat_seating: "edges".into(), ..ThemeModel::default() };
        let mut layout = LayoutState { view_w: 402.0, view_h: 297.0, bar_x: 0.0, bar_y: 60.0, bar_w: 402.0, bar_h: 46.0, ..LayoutState::default() };
        let cut = edge_cut(&tm, &layout) as f32;
        layout.candidates = vec![cell(16.7, cut, 30.0, 32.0), cell(47.7, cut, 30.0, 32.0)];
        assert!(edge_left_ok(&tm, &layout), "cells under the glass line are the design");
        let front = cat_rows(0, |enc| emit_cats(enc, &tm, &layout));
        assert!(matches!(front[..], [Some((_, bottom))] if bottom == 60.0), "only his part above the glass is drawn here, no free seat: {front:?}");
        for style in ["platen", "lcd", "scroll", "liquidIsland"] {
            let arch = ThemeModel { bar_style: style.into(), bar_opacity: Some(0.0), material: "matte".into(), ..tm.clone() };
            assert!(glass_covers(&arch, &layout), "{style} paints its own plate");
            assert!(edge_left_ok(&arch, &layout), "{style}: the cells under the plate are the design");
        }
        let clear = ThemeModel { bar_opacity: Some(0.0), material: "matte".into(), ..tm.clone() };
        assert!(!edge_left_ok(&clear, &layout), "no plate is painted, so the cell is drawn on him");
        let mut seated = layout.clone();
        seated.candidates.clear();
        let mut occupied = Occupied::of(&seated);
        occupied.claim(EdgeCats::of(&tm, &seated).left.opaque());
        assert!(!occupied.legal([EdgeCats::of(&tm, &seated).left.opaque()[0] + 1.0, cut as f64 + 5.0, 20.0, 20.0]), "his covered half is his too");
        layout.candidates = vec![cell(16.7, cut - 20.0, 30.0, 32.0)];
        assert!(!edge_left_ok(&tm, &layout), "a cell over the part that shows blocks him");
    }

    /// A phone bar 402 pt wide whose glass is `bar_y` below the view's top: the room the perched cats rise into.
    fn phone_bar(bar_y: f32) -> LayoutState {
        LayoutState { view_w: 402.0, view_h: 297.0, bar_x: 0.0, bar_y, bar_w: 402.0, bar_h: 46.0, ..LayoutState::default() }
    }

    fn tweaked(scale: f32, offset_x: f32) -> ThemeModel {
        ThemeModel { cat_seating: "perched".into(), cat_tweak: CatTweak { scale, offset_x }, ..ThemeModel::default() }
    }

    fn frames(tm: &ThemeModel, layout: &LayoutState) -> [[f64; 4]; 2] {
        perched_seats(tm, layout).1.map(|seat| seat.expect("both cats fit this bar").1)
    }

    fn cat_ops(tm: &ThemeModel, layout: &LayoutState) -> Vec<(u8, f32, f32, f32)> {
        let mut enc = Encoder::new(layout.view_w, layout.view_h, BudgetCfg::KEYBOARD_THEME);
        forget_built_cats();
        emit_cats(&mut enc, tm, layout);
        let bytes = enc.finish();
        let (mut at, mut cats) = (HEADER_LEN, Vec::new());
        while at < bytes.len() {
            if bytes[at] == OP_CAT {
                let f = |o: usize| f32::from_le_bytes(bytes[at + o..at + o + 4].try_into().expect("4 bytes"));
                cats.push((bytes[at + 4], f(8), f(12), f(16)));
            }
            at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
        }
        cats
    }

    #[test]
    fn a_theme_scale_sizes_the_perched_cats_but_never_past_the_room_above_the_glass() {
        let roomy = phone_bar(120.0);
        let plain = frames(&tweaked(1.0, 0.0), &roomy);
        for k in [0.65_f32, 1.2, 1.4] {
            let big = frames(&tweaked(k, 0.0), &roomy);
            for (p, b) in plain.iter().zip(&big) {
                assert!((b[3] / p[3] - f64::from(k)).abs() < 1e-9, "scale {k}: {p:?} -> {b:?}");
                assert!((b[2] / p[2] - f64::from(k)).abs() < 1e-9, "the width scales with the height");
            }
        }
        // 58.5 pt of room: the sculpted 米米莫 (72 pt canvas, 0.752 of it above the anchor) fits 1.08x at most.
        let tight = phone_bar(60.0);
        let room_scale = (60.0 - 1.5) / ((0.84 - 0.088) * 72.0);
        let left = frames(&tweaked(1.4, 0.0), &tight)[0];
        assert!((left[3] - 72.0 * room_scale).abs() < 1e-9, "{left:?}");
        // The canvas has clear space above the cat; what shows of it stays 1.5 pt under the keyboard's top edge.
        assert!(left[1] + 0.088 * left[3] >= 1.5 - 1e-9, "{left:?}");
        let natural = frames(&tweaked(1.0, 0.0), &tight)[0];
        assert!((natural[3] - 72.0).abs() < 1e-9, "untweaked the cat keeps its own size");
    }

    #[test]
    fn whether_cats_fit_is_asked_before_the_theme_makes_them_small() {
        // fit 0.5 of the sculpted 米米莫: over the smallest (0.45), so cats show; 65 % of it is under it and still drawn.
        let bar_y = (0.5 * (0.84 - 0.088) * 72.0 + 1.5) as f32;
        let layout = phone_bar(bar_y);
        let small = frames(&tweaked(0.65, 0.0), &layout);
        let plain = frames(&tweaked(1.0, 0.0), &layout);
        assert!((small[0][3] / plain[0][3] - 0.65).abs() < 1e-6, "{small:?} vs {plain:?}");
        let too_low = phone_bar(10.0);
        assert!(perched_seats(&tweaked(1.4, 0.0), &too_low).1.iter().all(Option::is_none), "a bar with no room has no perched cats at any scale");
    }

    #[test]
    fn an_offset_moves_the_cat_that_has_room_and_holds_the_one_at_its_end() {
        let layout = phone_bar(120.0);
        let plain = frames(&tweaked(1.0, 0.0), &layout);
        let right = frames(&tweaked(1.0, 0.25), &layout);
        // 莫莫 already sits at the right end: shifting right leaves her seat as it was, to the bit.
        assert_eq!(right[1], plain[1]);
        // 米米莫's search starts 0.25 of the glass further right, where the capsule's top is level: no slide.
        let (gw, unit) = (402.0, 1.0);
        let start = 46.0 / 2.0 - 4.0 * unit + 0.25 * gw;
        let w = 112.0;
        assert!((right[0][0] - (start - 0.1161 * w)).abs() < 1e-9, "{:?}", right[0]);
        assert!(right[0][0] > plain[0][0]);
        assert!(right[0][0] + right[0][2] <= right[1][0] + right[1][2], "米米莫 stays left of 莫莫's far edge");
        let left = frames(&tweaked(1.0, -0.25), &layout);
        assert_eq!(left[0], plain[0], "米米莫 at the left end does not move further left");
        assert!(left[1][0] < plain[1][0], "莫莫 comes toward him: {:?} vs {:?}", left[1], plain[1]);
    }

    #[test]
    fn the_cat_ops_draw_the_seats_a_host_reads() {
        let layout = phone_bar(120.0);
        for tm in [tweaked(1.0, 0.0), tweaked(1.3, 0.2), tweaked(0.7, -0.15)] {
            let seats = frames(&tm, &layout);
            let ops = cat_ops(&tm, &layout);
            for (who, f) in (0u8..).zip(seats) {
                let (cx, cy, h) = ((f[0] + f[2] / 2.0) as f32, (f[1] + f[3] / 2.0) as f32, f[3] as f32);
                // The body (clipped at the glass) and each paw are drawn from the same canvas.
                let mine: Vec<_> = ops.iter().filter(|o| o.0 == who).collect();
                assert!(!mine.is_empty() && mine.iter().all(|&&(_, x, y, s)| (x, y, s) == (cx, cy, h)), "{:?}: {mine:?} vs {f:?}", tm.cat_tweak);
            }
        }
    }

    /// Cats on different ends need 4 units between what shows of them (iOS `insetBy(dx: -4 * unit)` on one, Android
    /// `CatSeats.apart`), not 4 on each side of each.
    #[test]
    fn cats_four_units_apart_are_apart() {
        let arts = [CatArt::seated(0, "sculpted"), CatArt::seated(1, "sculpted")];
        let (w, h, unit) = (112.0, 72.0, 1.0);
        let left = [0.0, 0.0, w, h];
        let left_edge = (arts[0].bounds[0] + arts[0].bounds[2]) * w;
        let right_at = |gap: f64| Some((0.0, [left_edge + gap - arts[1].bounds[0] * w, 0.0, w, h], 0.0));
        assert!(apart(&arts, &[Some((0.0, left, 0.0)), right_at(5.0 * unit)], unit), "5 units apart");
        assert!(apart(&arts, &[Some((0.0, left, 0.0)), right_at(4.0 * unit)], unit), "4 units apart");
        assert!(!apart(&arts, &[Some((0.0, left, 0.0)), right_at(3.0 * unit)], unit), "3 units apart");
    }

    /// A phone's bar as the apps solve it: the glass 34 pt under the view's top (less room than a cat's own height),
    /// candidate cells all along it, the keys under it.
    fn phone_page() -> LayoutState {
        let mut layout = phone_bar(33.8);
        layout.candidates = (0..9).map(|i| cell(18.7 + 44.0 * i as f32, 40.85, 40.0, 34.0)).collect();
        layout.keys = column_layout().keys;
        layout.keys[0] = KeyMetric { x: 3.0, y: 90.0, w: 396.0, h: 200.0, ..layout.keys[0].clone() };
        layout
    }

    fn built(tm: &ThemeModel, layout: &LayoutState) -> [Option<BuiltCat>; 2] {
        cat_ops(tm, layout);
        built_cats()
    }

    /// The Mew C10 regression: a cat sized to the room above the glass has its canvas's clear top past the view's
    /// edge, and its clipped-away part under the glass over the cells. Judged on its canvas it was "not legal", so on
    /// every phone Core moved perched cats to the view's top corners. What shows of it is what is judged.
    #[test]
    fn perched_cats_on_a_phone_bar_sit_on_the_glass_over_its_cells() {
        let layout = phone_page();
        let tm = tweaked(1.0, 0.0);
        let (arts, seats) = perched_seats(&tm, &layout);
        let seats = seats.map(|s| s.expect("both cats fit the room above the glass"));
        assert!(seats.iter().all(|s| s.1[1] < 0.0), "the canvases' clear tops are past the view's edge: {seats:?}");
        let occupied = Occupied::of(&layout);
        for (art, &seat) in arts.iter().zip(&seats) {
            let shown = perched_shown(art, seat);
            assert!(occupied.legal(shown), "{shown:?}");
            assert!(shown[1] >= 1.5 - 1e-9, "the opaque top stays 1.5 pt under the view's edge: {shown:?}");
        }
        let cats = built(&tm, &layout);
        for (who, (cat, seat)) in cats.iter().zip(&seats).enumerate() {
            let cat = cat.unwrap_or_else(|| panic!("cat {who} drawn"));
            assert_eq!(cat.seat, CatSeat::Perched, "cat {who}: {cat:?}");
            assert_eq!(cat.frame, seat.1.map(|v| v as f32));
            assert_eq!(cat.shown, perched_shown(&arts[who], *seat).map(|v| v as f32));
        }
        // A cell reaching above the glass's edge under a cat is under the cat: the arrangement moves off it.
        let mut over_body = phone_page();
        let edge = cats[0].map(|c| c.shown[1] + c.shown[3]).expect("drawn");
        over_body.candidates[0].y = edge - 1.0;
        assert_eq!(built(&tm, &over_body).map(|c| c.map(|c| c.seat)), [Some(CatSeat::Free); 2]);
    }

    #[test]
    fn a_theme_scale_and_shift_move_the_perched_cats_core_draws_on_a_phone() {
        let layout = phone_page();
        let plain = built(&tweaked(1.0, 0.0), &layout).map(|c| c.expect("drawn"));
        let moved = built(&tweaked(0.8, 0.2), &layout).map(|c| c.expect("drawn"));
        assert!(moved.iter().all(|c| c.seat == CatSeat::Perched), "{moved:?}");
        assert!((moved[0].frame[3] / plain[0].frame[3] - 0.8).abs() < 1e-5, "{plain:?} -> {moved:?}");
        assert!(moved[0].frame[0] > plain[0].frame[0] + 0.15 * 402.0, "米米莫 moved right: {plain:?} -> {moved:?}");
    }

    /// A float panel (not a strip) has no glass to perch on: its cats take free seats, and the theme's size and shift
    /// act on those too, inside the view, legal, and 4 units apart.
    #[test]
    fn a_theme_scale_and_shift_act_on_free_seats_and_keep_them_legal() {
        let layout = column_layout();
        let occupied = Occupied::of(&layout);
        let plain = built(&tweaked(1.0, 0.0), &layout).map(|c| c.expect("drawn"));
        assert!(plain.iter().all(|c| c.seat == CatSeat::Free), "{plain:?}");
        for (scale, offset) in [(1.4_f32, 0.0_f32), (0.65, 0.25), (1.2, -0.25), (1.0, 0.25)] {
            let cats = built(&tweaked(scale, offset), &layout).map(|c| c.expect("drawn"));
            for (who, (c, p)) in cats.iter().zip(&plain).enumerate() {
                assert_eq!(c.seat, CatSeat::Free);
                // Recorded as f32: judged a hair inside, as the f64 seat was.
                let [x, y, w, h] = c.frame.map(f64::from);
                let f = [x + 1e-3, y + 1e-3, w - 2e-3, h - 2e-3];
                assert!(occupied.legal(f), "{scale} {offset}: cat {who} {f:?}");
                // find_seat may take a smaller size where the larger one has no room; never a larger one.
                assert!(c.frame[3] <= p.frame[3] * scale + 1e-3, "{scale}: {p:?} -> {c:?}");
            }
            let [a, b] = cats.map(|c| c.frame.map(f64::from));
            assert!(!overlaps(a, b), "{scale} {offset}: {cats:?}");
        }
        let big = built(&tweaked(1.2, 0.0), &layout).map(|c| c.expect("drawn"));
        assert!((big[0].frame[3] / plain[0].frame[3] - 1.2).abs() < 1e-5, "{plain:?} -> {big:?}");
        // The shift moves a cat by the glass's width times the offset, as far as the view and the page allow.
        let shifted = built(&tweaked(1.0, 0.1), &layout).map(|c| c.expect("drawn"));
        assert!((shifted[0].frame[0] - plain[0].frame[0] - 0.1 * 60.0).abs() < 1e-4, "{plain:?} -> {shifted:?}");
    }

    #[test]
    fn a_theme_scale_and_shift_act_on_the_layout_s_own_seats() {
        let mut layout = column_layout();
        layout.cats = [Some(CatPlace { cx: 200.0, cy: 40.0, size: 50.0, rot: 0.0 }), Some(CatPlace { cx: 300.0, cy: 40.0, size: 50.0, rot: 0.3 })];
        let plain = built(&tweaked(1.0, 0.0), &layout).map(|c| c.expect("drawn"));
        let tm = tweaked(1.2, 0.25);
        let cats = built(&tm, &layout).map(|c| c.expect("drawn"));
        assert!(cats.iter().all(|c| c.seat == CatSeat::Layout));
        // Scaled about the rule's centre, then 0.25 of the 60 pt glass to the right.
        assert!((cats[0].frame[3] - 60.0).abs() < 1e-4 && (cats[0].frame[1] + 30.0 - 40.0).abs() < 1e-4, "{cats:?}");
        assert!((cats[0].frame[0] - (plain[0].frame[0] - plain[0].frame[2] * 0.1 + 15.0)).abs() < 1e-3, "{plain:?} -> {cats:?}");
        assert_eq!(cats[1].rot, 0.3);
        let [x, _, w, h] = cats[1].frame;
        assert!(cats[1].shown[2] > w && cats[1].shown[3] > h && (cats[1].shown[0] + cats[1].shown[2] / 2.0 - (x + w / 2.0)).abs() < 1e-4, "a turned seat shows its turned frame: {cats:?}");
    }

    /// What a host reads is what the `CAT` ops draw, for every seat: perched, edge, the layout's own, free.
    #[test]
    fn built_cats_are_the_frames_the_cat_ops_draw() {
        let edges = ThemeModel { cat_seating: "edges".into(), ..ThemeModel::default() };
        let mut ruled = column_layout();
        ruled.cats = [Some(CatPlace { cx: 200.0, cy: 40.0, size: 50.0, rot: 0.0 }), None];
        let cases = [(tweaked(1.0, 0.0), phone_page(), [CatSeat::Perched; 2]), (tweaked(1.3, -0.2), column_layout(), [CatSeat::Free; 2]), (tweaked(1.0, 0.0), ruled, [CatSeat::Layout, CatSeat::Free])];
        for (tm, layout, seats) in cases {
            let ops = cat_ops(&tm, &layout);
            let cats = built_cats();
            for (who, seat) in (0u8..).zip(seats) {
                let c = cats[usize::from(who)].unwrap_or_else(|| panic!("{seats:?}: cat {who} drawn"));
                assert_eq!(c.seat, seat);
                let [x, y, w, h] = c.frame;
                let mine: Vec<_> = ops.iter().filter(|o| o.0 == who).collect();
                assert!(!mine.is_empty() && mine.iter().all(|&&(_, cx, cy, s)| (cx - (x + w / 2.0)).abs() < 1e-3 && (cy - (y + h / 2.0)).abs() < 1e-3 && (s - h).abs() < 1e-3), "{seat:?}: {mine:?} vs {c:?}");
            }
        }
        // Edge seating: 莫莫 at the right end in front, 米米莫 drawn by the bar, under the glass.
        let mut layout = phone_bar(60.0);
        layout.candidates.clear();
        let mut enc = Encoder::new(layout.view_w, layout.view_h, BudgetCfg::KEYBOARD_THEME);
        forget_built_cats();
        let e = EdgeCats::of(&edges, &layout);
        if edge_left_ok(&edges, &layout) {
            record_edge_left(&edges, &layout, &e.left);
        }
        emit_cats(&mut enc, &edges, &layout);
        let cats = built_cats();
        // The sculpted peek is as wide as it is tall, about the centre of BarFrame's wider seat.
        let right = cats[1].expect("莫莫 at the edge");
        assert_eq!((right.seat, right.frame), (CatSeat::Edge, e.right.canvas().map(|v| v as f32)));
        assert!((right.frame[2] - right.frame[3]).abs() < 1e-4 && (right.frame[0] + right.frame[2] / 2.0 - (e.right.frame[0] + e.right.frame[2] / 2.0) as f32).abs() < 1e-4, "{right:?}");
        assert_eq!(right.shown, cut_at(e.right.opaque(), band_line(&edges, &layout)).map(|v| v as f32));
        let left = cats[0].expect("米米莫 under the glass");
        assert_eq!(left.frame, e.left.canvas().map(|v| v as f32));
        assert_eq!(left.shown, cut_at(e.left.opaque(), edge_cut(&edges, &layout)).map(|v| v as f32), "his opaque part above the glass's band");
        assert!(left.shown[3] < left.frame[3] && left.shown[0] > left.frame[0], "{left:?}");
        // A new list forgets the last one's cats.
        forget_built_cats();
        assert_eq!(built_cats(), [None, None]);
    }

    #[test]
    fn untweaked_seats_are_the_seats_as_found_to_the_bit() {
        let layout = column_layout();
        let occupied = Occupied::of(&layout);
        let f = find_seat(&layout, &occupied, (60.0, 55.0), true).expect("seat");
        assert_eq!(CatTweak::NONE.scaled(f), f);
        assert_eq!(CatTweak::NONE.shifted(f, &layout, &occupied, None, 1.0), f);
        assert_eq!(CatTweak { scale: 1.0, offset_x: 0.0 }.shifted(f, &layout, &occupied, Some([0.0; 4]), 1.0), f);
    }

    /// A 402 pt phone's @meow bar with edge seating, as iOS `CandidateRegionLayout` lays it (s = 402 / 393): the glass
    /// from 0.24 of 米米莫's seat to 6 s short of the right edge, 52 pt under the view's top (the verifier's capture),
    /// the keys under it; one cell from the row's start to `row_end`.
    fn edge_phone(row_end: f32) -> LayoutState {
        let s = 402.0_f32 / 393.0;
        let left_w = 62.0 * s * 0.9135;
        let bar_x = 2.0 * s + 0.24 * left_w;
        let mut layout = LayoutState { view_w: 402.0, view_h: 391.0, bar_x, bar_y: 52.0, bar_w: 402.0 - 6.0 * s - bar_x, bar_h: 46.0 * s, ..LayoutState::default() };
        let row_left = bar_x + 12.0 * s;
        layout.candidates = vec![cell(row_left, layout.bar_y, row_end - row_left, layout.bar_h)];
        layout.keys = column_layout().keys;
        layout.keys[0] = KeyMetric { x: 3.0, y: 108.0, w: 396.0, h: 280.0, ..layout.keys[0].clone() };
        layout
    }

    /// Android `CandidateRegionLayout`'s row end: the chevron's left, 2 s and half its glyph left of 莫莫's chin.
    fn android_row_end(tm: &ThemeModel, layout: &LayoutState) -> f32 {
        let s = layout.bar_h / 46.0;
        let [rx, ry, rw, rh] = EdgeCats::of(tm, layout).right.frame.map(|v| v as f32);
        let chevron_y = layout.bar_y + layout.bar_h / 2.0 + 2.0 * s;
        let chin = rx + rw * ((chevron_y - 5.25 - ry) / rh - 0.66).max(0.0);
        chin - 2.0 * s - 8.75 - 34.0 * s / 2.0
    }

    /// iOS round-4 verifier (d): on a 402 pt phone 莫莫's edge seat starts at x 339.67, the idle status ends at 343 and
    /// typed candidates at 349. Judged on his whole seat he was never at his edge on an iOS @meow bar; what shows of him
    /// above the glass's band is clear of the row, so he sits there on both apps' rows, in every art.
    #[test]
    fn momo_keeps_his_edge_over_the_row_that_runs_under_his_chin() {
        for art in ["sculpted", "classic", "pixel", "centenary"] {
            let tm = ThemeModel { cat_seating: "edges".into(), cat_art: art.into(), ..ThemeModel::default() };
            let android = android_row_end(&tm, &edge_phone(343.0));
            for (app, row_end) in [("iOS idle status", 343.0), ("iOS typed candidates", 349.0), ("Android row", android)] {
                let layout = edge_phone(row_end);
                assert!((EdgeCats::of(&tm, &layout).right.frame[0] - 339.67).abs() < 0.01, "the verifier's seat");
                assert!(edge_left_ok(&tm, &layout), "{art} {app}: 米米莫 at his edge");
                let cats = built(&tm, &layout).map(|c| c.map(|c| c.seat));
                assert_eq!(cats[1], Some(CatSeat::Edge), "{art} {app} ({row_end}): 莫莫 at his edge");
            }
        }
        // A cell reaching above the glass into his face still moves him.
        let tm = ThemeModel { cat_seating: "edges".into(), ..ThemeModel::default() };
        let mut over_face = edge_phone(343.0);
        over_face.candidates.push(cell(350.0, 30.0, 30.0, 20.0));
        assert_eq!(built(&tm, &over_face)[1].map(|c| c.seat), Some(CatSeat::Free));
    }

    /// The parts of who's `CAT` ops in `emit` as (clip top, clip bottom), `None` for a bare `CAT`.
    fn cat_rows(who: u8, emit: impl FnOnce(&mut Encoder)) -> Vec<Option<(f32, f32)>> {
        let mut enc = Encoder::new(402.0, 391.0, BudgetCfg::KEYBOARD_THEME);
        emit(&mut enc);
        let bytes = enc.finish();
        let (mut at, mut clip, mut rows) = (HEADER_LEN, None, Vec::new());
        while at < bytes.len() {
            let f = |o: usize| f32::from_le_bytes(bytes[at + o..at + o + 4].try_into().expect("4 bytes"));
            match bytes[at] {
                OP_CLIP => clip = Some((f(8), f(8) + f(16))),
                OP_POP => clip = None,
                OP_CAT if bytes[at + 4] == who => rows.push(clip),
                _ => {}
            }
            at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
        }
        rows
    }

    /// iOS verifier v2-d3-left-zoom: on a theme whose `belowPopup` overlay paints a band across the view's top, the edge
    /// 米米莫, drawn whole with the bar, lay under it, and only his chin showed above the glass. His part under the glass
    /// is drawn with the bar and the part above it with the cats, parted on a whole point at the glass's top.
    #[test]
    fn the_edge_mimimo_is_parted_at_the_glass_so_his_head_is_drawn_with_the_cats() {
        let tm = ThemeModel { cat_seating: "edges".into(), ..ThemeModel::default() };
        let mut layout = edge_phone(343.0);
        layout.bar_y = 52.4;
        let pal = tm.light.clone();
        let under = cat_rows(0, |enc| emit_candidate_bar(enc, &tm, &pal, &layout, &Plates::default()));
        let front = cat_rows(0, |enc| emit_cats(enc, &tm, &layout));
        let canvas = EdgeCats::of(&tm, &layout).left.canvas().map(|v| v as f32);
        assert_eq!(under.len(), 1, "{under:?}");
        assert_eq!(front.len(), 1, "{front:?}");
        let (Some((u0, u1)), Some((f0, f1))) = (under[0], front[0]) else { panic!("both parts are clipped: {under:?} {front:?}") };
        assert_eq!((u0, f1), (52.0, 52.0), "parted at the glass's top, on a whole point");
        assert!(f0 < canvas[1] && u1 > canvas[1] + canvas[3], "together they are all of him: {front:?} {under:?} {canvas:?}");
        let head = EdgeCats::of(&tm, &layout).left.opaque();
        assert!(head[1] < 52.0 - 20.0, "his head rises 20 pt and more above the glass: {head:?}");
        // With no edge seat for him, neither part is drawn.
        layout.cats[0] = Some(CatPlace { cx: 200.0, cy: 30.0, size: 40.0, rot: 0.0 });
        assert!(cat_rows(0, |enc| emit_candidate_bar(enc, &tm, &pal, &layout, &Plates::default())).is_empty());
    }

    /// Round-4 verifier (d3): a free or layout seat drew auto, sculpted and sakura cats in the classic art, while the edges
    /// and perched seats draw Core's sculpted clay. Every seat draws the theme's art; the classic seats stay as they were.
    #[test]
    fn a_whole_cat_wears_the_theme_s_art_and_its_seat_is_the_canvas_drawn() {
        let layout = column_layout();
        for (art, style, pose) in [("sculpted", CAT_STYLE_SCULPTED, CAT_POSE_PEEK), ("sakura", CAT_STYLE_SCULPTED, CAT_POSE_PEEK), ("classic", CAT_STYLE_CLASSIC, CAT_POSE_SIT), ("pixel", CAT_STYLE_PIXEL, CAT_POSE_SIT), ("centenary", CAT_STYLE_CENTENARY, CAT_POSE_SIT)] {
            let tm = ThemeModel { cat_seating: "perched".into(), cat_art: art.into(), ..ThemeModel::default() };
            let mut enc = Encoder::new(402.0, 297.0, BudgetCfg::KEYBOARD_THEME);
            forget_built_cats();
            emit_cats(&mut enc, &tm, &layout);
            let cats = built_cats();
            let bytes = enc.finish();
            let mut at = HEADER_LEN;
            while at < bytes.len() {
                if bytes[at] == OP_CAT {
                    let who = bytes[at + 4];
                    let flags = u16::from_le_bytes([bytes[at + 6], bytes[at + 7]]);
                    assert_eq!((cat_style(flags), bytes[at + 5]), (style, pose), "{art}: cat {who}");
                    let c = cats[usize::from(who)].expect("recorded");
                    assert_eq!(c.seat, CatSeat::Free);
                    let aspect = c.frame[2] / c.frame[3];
                    assert!((aspect - cat_aspect(who, pose, flags)).abs() < 1e-4, "{art}: cat {who} {c:?}");
                }
                at += usize::from(u16::from_le_bytes([bytes[at + 2], bytes[at + 3]]));
            }
        }
    }

    #[test]
    fn the_cats_line_holds_scale_and_offset_to_the_studio_ranges() {
        let parse = |line: &str| {
            let mut tm = ThemeModel::default();
            tm.apply_cats(&mut crate::builder::ugc::Words::new(line)).expect("parses");
            tm.cat_tweak
        };
        assert_eq!(parse("perched style centenary scale 105%"), CatTweak { scale: 1.05, offset_x: 0.0 });
        assert_eq!(parse("perched scale 1.2 offset -0.1"), CatTweak { scale: 1.2, offset_x: -0.1 });
        assert_eq!(parse("perched offsetX 10%"), CatTweak { scale: 1.0, offset_x: 0.1 });
        assert_eq!(parse("perched scale 300% offset -40%"), CatTweak { scale: 1.4, offset_x: -0.25 });
        assert_eq!(parse("perched scale 10%"), CatTweak { scale: 0.65, offset_x: 0.0 });
        assert_eq!(parse("edges classic"), CatTweak::NONE);
        let mut tm = ThemeModel::default();
        assert!(tm.apply_cats(&mut crate::builder::ugc::Words::new("perched scale NaN")).is_err());
    }
}
