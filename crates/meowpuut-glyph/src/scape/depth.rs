//! The depth (縱深) passes of the picture (Kotlin `GlyphScape`'s `theme.deep`
//! paths): the mist between planes, the lamps' halos and the landmarks'
//! shadows, the day sky's gradation and the night's own sky, fireflies, the
//! ground in fine pixels whose type is set closer where it is near, the strips
//! the land is laid in, the near corner, and the key that says when a plane has
//! gone a whole cell.

use super::*;

/// What the fine ground is made of: rows of cells `cell` points high, one run per row, and the pattern rows its pixels are counted in.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundGeometry {
    pub cell: i32,
    pub m: i32,
    pub rows: i32,
    pub cols: i32,
    pub top: f64,
    pub span: f64,
    pub row_at: Vec<i32>,
}

impl GroundGeometry {
    /// The top of row `row`.
    #[must_use]
    pub fn y(&self, row: i32) -> f64 {
        self.top + f64::from(row) * f64::from(self.cell)
    }

    /// How far down the ground row `row` lies, 0 at the horizon to 1 at the bottom.
    #[must_use]
    pub fn g0(&self, row: i32) -> f64 {
        ((self.y(row) + f64::from(self.cell) / 2.0 - self.top) / self.span).min(1.0)
    }

    /// How fast the row goes by against the world's mileage (the near rows faster).
    #[must_use]
    pub fn speed(&self, row: i32) -> f64 {
        0.5 + GROUND_RUSH * self.g0(row)
    }
}

/// Which layer of the picture: the sky's own, or one of [`Scape::layers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Sky,
    Layer(usize),
}

fn mix(a: u32, b: u32, t: f64) -> u32 {
    night::mix(a, b, t)
}

/// The Bayer threshold of the fine pixel at (`x`, `y`) points.
fn bay(x: f64, y: f64) -> f64 {
    bayer((x / FINE).floor() as i32, (y / FINE).floor() as i32)
}

fn day(name: &str) -> u32 {
    scenes::hue(name, false).unwrap_or(0)
}

impl Scape {
    // ---- the motion: whole cells -------------------------------------------------------------------

    /// With depth, the journey's cells to a unit: the layer the cats walk on goes a cell (two at four points to the cell) a step of three units.
    #[must_use]
    pub fn walk_gain(&self) -> f64 {
        let w = &self.layers[self.walk];
        if w.spec.speed > 0.0 {
            (if w.cell <= 4 { 2.0 } else { 1.0 }) * f64::from(w.cell) / (8.0 * STEP_UNITS * w.spec.speed)
        } else {
            0.5
        }
    }

    /// Where the land stands, by whole cells: a number that changes when a layer or a row of the ground has gone a cell
    /// (not the cats' step, nor what passes in front: see [`Scape::motion_key`]).
    #[must_use]
    pub fn land_key(&self, world: &World) -> i64 {
        let run = world.run();
        let mix = |h: i64, v: i64| h.wrapping_mul(31).wrapping_add(v);
        let cells = |l: &Layer| (run * l.spec.speed * 8.0 / f64::from(l.cell)).floor() as i64;
        let mut h: i64 = 1_125_899_906_842_597;
        for l in self.layers[self.n_back..].iter().chain(&self.layers[..self.n_back]) {
            h = mix(h, cells(l));
        }
        h = mix(h, cells(&self.sky));
        if let Some(geo) = self.ground_geometry(&world.theme) {
            for row in 0..geo.rows {
                h = mix(h, i64::from(round(run * geo.speed(row) * 8.0 / f64::from(geo.cell))));
            }
        }
        h
    }

    /// Where everything stands, by whole cells: a number that changes when a layer, a row of the ground, a step of
    /// the cats or what passes in front has gone a cell. A tick in which it has not changed is not drawn.
    #[must_use]
    pub fn motion_key(&self, world: &World) -> i64 {
        let mix = |h: i64, v: i64| h.wrapping_mul(31).wrapping_add(v);
        let mut h = self.land_key(world);
        h = mix(h, (f64::from(world.target) / STEP_UNITS + 0.5).floor() as i64);
        if fore::has_fore(self.preset.name) {
            h = mix(h, (self.fore_at(world) / 4.0).floor() as i64);
        }
        h
    }

    // ---- what is nearest ----------------------------------------------------------------------------

    /// The near drawing's state as of this tick.
    #[must_use]
    pub fn near_state(&self, world: &World) -> fore::State {
        let t = &world.theme;
        fore::State {
            scene: self.preset.name,
            width: self.width,
            height: self.height,
            lift: self.lift,
            dark: t.dark,
            still: t.still,
            clock_ms: f64::from(world.tick) * 1000.0 / 12.0,
            key_at_ms: f64::from(world.last_move) * 1000.0 / 12.0,
            gust: !t.still,
        }
    }

    /// Where what passes in front stands, left edge, in points: its place by the mileage, or the held place.
    #[must_use]
    pub fn fore_at(&self, world: &World) -> f64 {
        match self.fore_fix {
            Some(f) => f * self.width,
            None => fore::passes_at(world.fore_run(), 0.0) + if world.theme.deep { 0.0 } else { fore::sway(&self.near_state(world)) },
        }
    }

    /// What is nearest, drawn into the picture (when it is not drawn live by its own list, [`Scape::live_near`]): the corner's bank and,
    /// now and then, something that passes in front. Nothing above the keyboard's top edge.
    pub fn draw_near(&self, world: &World, sink: &mut dyn Sink, c: Colors, front: bool) {
        let st = self.near_state(world);
        if !front && !self.no_frame {
            if world.fog < 1.0 {
                fore::draw_frame(&mut fore::TopClip { g: &mut fore::Fade { g: &mut *sink, alpha: world.fog }, min_y: 0.0 }, c, &st);
            } else {
                fore::draw_frame(&mut fore::TopClip { g: &mut *sink, min_y: 0.0 }, c, &st);
            }
        }
        if world.fog >= fore::FOG_CLEAR && fore::has_fore(self.preset.name) {
            fore::draw_fore(&mut fore::TopClip { g: sink, min_y: 0.0 }, c, &st, self.fore_at(world), 0.0);
        }
    }

    // ---- light and shade -----------------------------------------------------------------------------

    /// How low the light is, 0 (high) to 1 (at the horizon): the shadows go longer with it.
    #[must_use]
    pub fn low_light(&self) -> f64 {
        self.disc_spec().map_or(0.4, |d| ((d.y - 0.1) / 0.4).clamp(0.0, 1.0))
    }

    /// The ink of a flank turned from the light: cooler than the ink by day (the blue), the dark paper at night.
    pub(super) fn shade_ink(c: Colors, dark: bool) -> u32 {
        if dark {
            c.paper
        } else {
            mix(c.ink, day("blue"), 0.55)
        }
    }

    /// A landmark's shadow: a wedge of two steps of a screen laid along the ground from its foot away from the light.
    pub(super) fn cast_shadows(&self, sink: &mut dyn Sink, c: Colors, dark: bool, l: &Layer) {
        if l.spec.marks.is_none() {
            return;
        }
        let side = -self.sun_side;
        let low = self.low_light();
        let stamp = l.stamp();
        let tone = Self::shade_ink(c, dark);
        for i in 0..l.n {
            if l.mark_col[i] != 0 || (i > 0 && l.mark_col[i - 1] == 0) {
                continue;
            }
            let Some(pat) = l.mark_pat[i] else { continue };
            let w = pat.first().map_or(0, |r| r.len()) as f64 * stamp;
            let tall = pat.len() as f64 * stamp;
            let foot = f64::from(l.mark_top[i]) + tall;
            let x0 = i as f64 * l.sub;
            let len = round(tall * (0.45 + 0.9 * low)).min(44);
            for b in 0..2 {
                let mut a = 0;
                while a < len - b * 10 {
                    let af = f64::from(a);
                    let x = if side < 0 { x0 - af - 2.0 } else { x0 + w + af };
                    let edge = if f64::from(a) < f64::from(len) / 2.0 { 0.5 } else { 0.25 };
                    if bayer(((x as i32) >> 1).wrapping_add(l.off_i), b) < edge {
                        sink.rect(x, foot + 2.0 + f64::from(b) * 2.0, 2.0, 2.0, tone);
                    }
                    a += 2;
                }
            }
        }
    }

    /// A lamp lit at night has a small halo: two steps of a warm screen drawn before its layer, and now and then it gutters.
    pub(super) fn lamp_glow(&self, world: &World, sink: &mut dyn Sink, c: Colors, l: &Layer, from: usize, to: usize) {
        if l.spec.marks.is_none() {
            return;
        }
        let f = FINE;
        let stamp = l.stamp();
        let big = round(stamp / l.sub).max(1) as usize;
        let tone = mix(scenes::hue("gold", true).unwrap_or(0), c.paper, 0.45);
        let mut i = from - from % big;
        while i < to.min(l.n) {
            let col = l.mark_col[i];
            if let (true, Some(pat)) = (col >= 0, l.mark_pat[i]) {
                for (r, line) in pat.iter().enumerate() {
                    if line.as_bytes().get(col as usize) != Some(&b'o') {
                        continue;
                    }
                    let cx = i as f64 * l.sub + stamp / 2.0;
                    let cy = f64::from(l.mark_top[i]) + (r as f64 + 0.5) * stamp;
                    if !(cx.is_finite() && cy.is_finite()) {
                        continue; // (a picture of no size has no lamps to light)
                    }
                    let wi = (i as i32).wrapping_add(l.off_i);
                    let gutters = !world.theme.still && world.epoch.wrapping_add((h2(wi, r as i32) * 8.0) as i32) % 9 == 0;
                    let rad = 12 - if gutters { 4 } else { 0 };
                    let radf = f64::from(rad);
                    let mut y = cy - radf;
                    while y <= cy + radf {
                        let mut x = cx - radf;
                        while x <= cx + radf {
                            let d = (x - cx).hypot(y - cy);
                            if d <= radf && bay(x, y) < if d < f64::from(rad / 2) { 0.5 } else { 0.25 } {
                                sink.rect(f64::from(round(x / f)) * f, f64::from(round(y / f)) * f, f, f, tone);
                            }
                            x += f;
                        }
                        y += f;
                    }
                }
            }
            i += big;
        }
    }

    // ---- the sky's light -------------------------------------------------------------------------------

    /// By day the sky is a gradation (the ukiyo-e's ぼかし): a blue band along its top, and the sun's colour over the horizon when the sun is low.
    pub(super) fn day_sky(&self, sink: &mut dyn Sink, c: Colors) {
        let top = (-self.lift).max(0.0); // nothing above the keyboard's top edge: the strip there is the candidates'
        let hor = self.height.min(self.ground_y);
        let f = FINE;
        let d = self.disc_spec();
        if hor - top > 44.0 && !d.is_some_and(|d| d.earth) {
            let tone = mix(day("blue"), c.paper, 0.25);
            let mut y = top;
            while y < top + 24.0 {
                let dd = if y < top + 8.0 {
                    0.5
                } else if y < top + 16.0 {
                    0.25
                } else {
                    0.12
                };
                let (wx0, wx1) = self.window_x(f);
                let mut x = (wx0 / f).floor() * f;
                while x < wx1 {
                    if bay(x, y) < dd {
                        sink.rect(x, y, f, f, tone);
                    }
                    x += f;
                }
                y += f;
            }
        }
        if let Some(d) = d.filter(|d| d.sun && d.y >= 0.4) {
            let tone = match hue(d.hue, false) {
                0 => c.red,
                h => h,
            };
            let mut y = hor - 16.0;
            while y < hor {
                let dd = if y >= hor - 8.0 { 0.25 } else { 0.12 };
                let (wx0, wx1) = self.window_x(f);
                let mut x = (wx0 / f).floor() * f;
                while x < wx1 {
                    if bay(x, y) < dd {
                        sink.rect(x, y, f, f, tone);
                    }
                    x += f;
                }
                y += f;
            }
        }
    }

    /// The night sky, under the stars and behind everything: its glow (thicker toward the horizon and round the moon), and what the
    /// place has in it: the Milky Way, the aurora, the crater's glow.
    pub(super) fn night_sky(&self, world: &World, sink: &mut dyn Sink, c: Colors) {
        let n = night::of(self.preset.name);
        let top = -self.lift;
        let hor = self.height.min(self.ground_y);
        if hor <= top {
            return;
        }
        let f = FINE;
        let d = self.disc_spec();
        let rad = match (self.disc_x, d) {
            (Some(_), Some(d)) => d.r * self.height * self.disc_scale,
            _ => 0.0,
        };
        let earth = d.is_some_and(|d| d.earth);
        let theme = &world.theme;
        let plain = theme.still || theme.lv() == 0;
        let glow = if n.no_glow { 0 } else { n.glow.unwrap_or(night::AIR) };
        let span = (hor - top).max(1.0);
        if glow != 0 {
            let mut y = top;
            while y < hor {
                let base = 0.06 + 0.5 * ((y - top) / span).powf(1.7);
                let (wx0, wx1) = self.window_x(f);
                let mut x = (wx0 / f).floor() * f;
                while x < wx1 {
                    let mut dd = base;
                    if let (true, false, Some(dx0)) = (rad > 0.0, earth, self.disc_x) {
                        let qq = (x - dx0).hypot(y - self.disc_y) / (rad * 3.0 + 30.0);
                        if qq < 1.0 {
                            dd += 0.55 * (1.0 - qq) * (1.0 - qq);
                        }
                    }
                    if bay(x, y) < dd {
                        sink.rect(x, y, f, f, glow);
                    }
                    x += f;
                }
                y += f;
            }
        }
        if n.milky {
            // the Milky Way: a band of fine stars across the sky, going by with it
            let drift = self.sky.off_i.wrapping_mul(self.sky.sub as i32);
            let (wx0, wx1) = self.window_x(1.0);
            for x in wx0.floor() as i32..wx1.ceil() as i32 {
                let wx = x.wrapping_add(drift);
                let xf = f64::from(x);
                let mid = top + (xf - self.width * 0.12) * 0.42 - 4.0;
                let from = (top.floor() as i32).max((mid - 40.0).floor() as i32);
                let until = (hor.floor() as i32).min((mid + 40.0).ceil() as i32);
                for y in from..until {
                    let yf = f64::from(y);
                    let dd = ((xf - self.width * 0.12) * 0.42 - (yf - top) + 4.0).abs() / 15.0;
                    let k = 0.2 * (-dd * dd).exp() * (0.5 + n2(f64::from(wx) * 0.035, yf * 0.035, 71));
                    let u = h2(wx, y.wrapping_add(900));
                    if u < k {
                        sink.rect(xf, yf, 1.0, 1.0, if u < k * 0.2 { c.ink } else { night::MOON });
                    }
                }
            }
        }
        if n.aurora {
            // the aurora: curtains that hang from the top of the sky and move slowly
            let ep = if plain { 0 } else { world.epoch };
            let (wx0, wx1) = self.window_x(f);
            let mut x = (wx0 / f).floor() * f;
            while x < wx1 {
                let u = x * 0.011 + f64::from(ep) * 0.012;
                let y0 = top + 4.0 + 22.0 * n1(u, 61);
                let len = 22.0 + 44.0 * n1(u * 1.7 + 3.0, 62);
                let fold = 0.3 + 0.7 * n1(u * 2.6, 64);
                let color = match hue(Some(if n1(u * 0.6, 63) > 0.5 { "green" } else { "cyan" }), theme.dark) {
                    0 => night::MOON,
                    h => h,
                };
                let mut y = f64::from(round(y0 / f)) * f;
                while y < y0 + len && y < hor {
                    if bay(x, y) < 0.8 * fold * (1.0 - (y - y0) / len) {
                        sink.rect(x, y, f, f, color);
                    }
                    y += f;
                }
                x += f;
            }
        }
        if n.crater {
            // the crater lights the air above it
            if let Some(l) = self.layers[..self.n_back].iter().find(|l| l.spec.lava) {
                let cx = l.spec.at * self.width;
                let cy = f64::from(l.ridge[l.at_x(cx)]) - 4.0;
                let r = 64.0;
                let mut y = cy - r;
                while y < cy + r * 0.4 {
                    let mut x = cx - r;
                    while x < cx + r {
                        let dd = (x - cx).hypot((y - cy) * 1.2) / r;
                        if dd < 1.0 && bay(x, y) < 0.7 * (1.0 - dd) * (1.0 - dd) {
                            sink.rect(f64::from(round(x / f)) * f, f64::from(round(y / f)) * f, f, f, night::CRATER);
                        }
                        x += f;
                    }
                    y += f;
                }
            }
        }
    }

    /// Fireflies: a few points of light over the near land, each on and off in its own time (they move with the turn of the type).
    pub(super) fn fireflies(&self, world: &World, sink: &mut dyn Sink, c: Colors, n: i32) {
        let t = world.epoch;
        let tf = f64::from(t);
        let f = FINE;
        let glow = mix(night::FIREFLY, c.paper, 0.6);
        for k in 0..n {
            if modi(t.wrapping_add(k * 3), 9) >= 5 {
                continue;
            }
            let kf = f64::from(k);
            let x = f64::from(round((h2(k, 81) * self.width + 7.0 * (tf * 0.21 + kf).sin()) / f)) * f;
            let low = k % 3 == 0;
            let at = if low { self.height * (0.35 + 0.5 * h2(k, 83)) } else { self.ridge_at(x) - 8.0 - 30.0 * h2(k, 82) };
            let y = f64::from(round((at + 4.0 * (tf * 0.17 + kf * 2.0).sin()) / f)) * f;
            sink.rect(x - f, y, 3.0 * f, f, glow);
            sink.rect(x, y - f, f, 3.0 * f, glow);
            sink.rect(x, y, f, f, night::FIREFLY);
        }
    }

    /// The air between two planes: what is behind thins into the paper just above the ridge of the plane about to be drawn.
    pub(super) fn mist(&self, world: &World, sink: &mut dyn Sink, c: Colors, l: &Layer, from: usize, to: usize) {
        let sub = l.sub;
        let h = MIST_HEIGHT;
        let r2 = match (self.disc_x, self.disc_spec()) {
            (Some(_), Some(d)) => {
                let r = d.r * self.height * self.disc_scale + 1.0;
                r * r
            }
            _ => -1.0,
        };
        let ep = f64::from(world.epoch);
        let color = if world.theme.night() { night::AIR } else { c.paper };
        for i in from..to.min(l.n) {
            let top = f64::from(l.ridge[i]);
            if top.is_nan() || top <= 0.0 || top > self.height {
                continue;
            }
            let shift_col = f64::from((i as i32).wrapping_add(l.off_i)) * sub;
            let thick = 0.7 + 0.6 * n1(shift_col * 0.015 + ep * 0.04, 81);
            let mut y = (top - h).floor() as i32;
            while f64::from(y) < top {
                let yf = f64::from(y);
                let share = ((yf - (top - h)) / h).powf(1.4) * MIST_SHARE * thick;
                if share > 0.0 {
                    for a in 0..sub as i32 {
                        let x = i as f64 * sub + f64::from(a);
                        let xw = (shift_col as i32).wrapping_add(a);
                        let outside = r2 < 0.0 || self.disc_x.is_some_and(|dx| (x - dx) * (x - dx) + (yf - self.disc_y) * (yf - self.disc_y) > r2);
                        if bayer(xw, y) < share && outside {
                            sink.rect(x, yf, 1.0, 1.0, color);
                        }
                    }
                }
                y += 1;
            }
        }
    }

    // ---- the ground in fine pixels -----------------------------------------------------------------------

    /// The ground's rows for this place, or `None` when it has none (or the picture is not a deep one).
    #[must_use]
    pub fn ground_geometry(&self, theme: &Theme) -> Option<GroundGeometry> {
        if !theme.deep {
            return None;
        }
        self.ground_spec?;
        let span = self.height - self.ground_y;
        let level = theme.lv();
        let cell = [12, 10, 6, 4][level];
        let sub = FINE;
        let m = (f64::from(cell) / sub) as i32;
        let least = [8, 6, 4, 4][level];
        let most = [12, 10, 8, 8][level];
        let mut row_at = Vec::new();
        let mut y = self.ground_y;
        let mut at = 0.0f64;
        while y < self.height + self.tail + f64::from(cell) {
            let g0 = ((y - self.ground_y) / span).min(1.0);
            row_at.push(at.floor() as i32);
            let size = (round((f64::from(least) + f64::from(most - least + 1) * g0.powf(1.15)) / 2.0).wrapping_mul(2)).clamp(least, most);
            at += 2.0 * sub / f64::from(size);
            y += sub;
        }
        let mut rows = 0;
        y = self.ground_y;
        while y < self.height + self.tail {
            rows += 1;
            y += f64::from(cell);
        }
        Some(GroundGeometry { cell, m, rows, cols: (self.width / f64::from(cell)).ceil() as i32, top: self.ground_y, span, row_at })
    }

    /// The ground in pixels of one size and type of one size: near and far are told by how close the type is set, how dark it is,
    /// and how fast it goes by. Each row stands a whole number of its cells on.
    pub(super) fn draw_ground_fine(&self, ctx: &Ctx, sink: &mut dyn Sink, p: &mut Probe) {
        let Some(geo) = self.ground_geometry(&ctx.world.theme) else { return };
        let (x0, x1) = self.window_x(0.0);
        let cell = f64::from(geo.cell.max(1));
        let (from, to) = ((x0 / cell).floor() as i32 - 1, ((x1 / cell).ceil() as i32 + 1).min(geo.cols));
        for row in 0..geo.rows {
            let exact = ctx.world.run() * geo.speed(row) * 8.0 / f64::from(geo.cell);
            self.draw_ground_row(ctx, sink, p, &geo, row, from.max(0), to, round(exact));
        }
        sink.layer_end();
    }

    /// One row of the fine ground, cells `from` until `to` of it, as it lies when the row has gone `off` cells.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_ground_row(&self, ctx: &Ctx, sink: &mut dyn Sink, p: &mut Probe, geo: &GroundGeometry, row: i32, from: i32, to: i32, off: i32) {
        let Some(spec) = self.ground_spec else { return };
        let world = ctx.world;
        let cell = geo.cell;
        let m = geo.m.max(1);
        let sub = FINE;
        let y = geo.y(row);
        let g0 = geo.g0(row);
        let mut paint = PAINT;
        paint.m = m;
        paint.plane = 0.34 * (1.0 - g0) * (1.0 - g0);
        if world.theme.night() {
            // the ground in the moon's light, darker toward the viewer
            let (share, hue) = night::ground(spec.kind);
            paint.night_body = (share * (1.0 - 0.55 * g0) * 20.0 + 0.5).floor() / 20.0;
            paint.night_hue = hue;
            paint.night_dim = ((0.6 - 0.4 * g0) * 10.0 + 0.5).floor() / 10.0;
        }
        paint.weight = if g0 > 0.5 {
            700
        } else if g0 > 0.22 {
            500
        } else {
            400
        };
        paint.dense = NEAR_CLOSE * g0 * g0 - NEAR_FAR * (1.0 - g0) * (1.0 - g0);
        let wide = 2.0 - 1.3 * g0;
        let mm = (m * m) as usize;
        let mut v = vec![0.0f64; mm];
        let last = geo.row_at.len().saturating_sub(1);
        for col in from..to {
            let mut accent = Accent::None;
            let mut lit = false;
            let mut spark = false;
            for (k, slot) in v.iter_mut().enumerate() {
                let k = k as i32;
                let (a, b) = (k % m, k / m);
                let px = f64::from(col * m + a) * sub + sub / 2.0;
                let py = y + f64::from(b) * sub + sub / 2.0;
                p.reset();
                let fine = (col.wrapping_add(off).wrapping_mul(m).wrapping_add(a), row * m + b);
                let pattern_row = geo.row_at.get(((row * m + b) as usize).min(last)).copied().unwrap_or(0);
                let ux = (px - self.width / 2.0 + f64::from(off.wrapping_mul(cell))) * wide;
                let d = self.ground(world, &spec, ux, pattern_row, ((py - self.ground_y) / geo.span).min(1.0), px, Some(fine), p);
                *slot = self.finish(world, p, d, px, py);
                if p.acc {
                    accent = if p.hue != 0 { Accent::Hue(p.hue) } else { Accent::Vermilion };
                }
                if p.lit {
                    lit = true;
                    if *slot >= 0.9 {
                        spark = true;
                    }
                }
            }
            paint.firm = lit;
            paint.bright = spark;
            let job = CellJob {
                x: f64::from(col * cell),
                y,
                cell,
                part: p.pool,
                wx: col.wrapping_add(off),
                row,
                seed: 40,
                cover: true,
                accent,
                sign: None,
            };
            self.paint_cell(ctx, sink, &v, &paint, &job);
        }
    }

    // ---- the strips the land is laid in --------------------------------------------------------------------

    /// The layers a strip holds, far to near: the land and the sky that move with the mileage (not a sky with a sun in it). Empty when
    /// the land is not laid in strips (no depth, the safe drawing, a still picture, the lightest and the highest levels: as Android).
    #[must_use]
    pub fn strippable(&self, theme: &Theme) -> Vec<Which> {
        if !self.strips || !theme.deep || theme.opaque || theme.still || !(1..=2).contains(&theme.lv()) {
            return Vec::new();
        }
        let mut all = vec![Which::Sky];
        all.extend((0..self.n_back).rev().map(Which::Layer));
        all.extend((self.n_back..self.layers.len()).rev().map(Which::Layer));
        all.into_iter()
            .filter(|&w| {
                let l = self.layer(w);
                (l.spec.shape != LandShape::Cone || l.spec.speed == 0.0) && !(w == Which::Sky && self.disc_x.is_some() && !self.disc_late)
            })
            .collect()
    }

    /// The layer `w`.
    #[must_use]
    pub fn layer(&self, w: Which) -> &Layer {
        match w {
            Which::Sky => &self.sky,
            Which::Layer(k) => &self.layers[k.min(self.layers.len() - 1)],
        }
    }

    /// The layers drawn after `w`.
    pub(super) fn later_of(&self, w: Which) -> Vec<&Layer> {
        match w {
            Which::Sky => self.layers[self.n_back..].iter().chain(&self.layers[..self.n_back]).collect(),
            Which::Layer(k) if k < self.n_back => self.layers[self.n_back..].iter().chain(&self.layers[..k]).collect(),
            Which::Layer(_) => Vec::new(),
        }
    }

    /// The rows (points) of a layer that can be seen: from the highest it can reach to where land in front of it takes over.
    #[must_use]
    pub fn strip_band(&self, w: Which) -> (f64, f64) {
        let l = self.layer(w);
        if l.spec.kind == LayerKind::Stems {
            return (-self.lift, self.height + self.tail); // bamboo stands the whole height
        }
        let reach = match l.spec.kind {
            LayerKind::Skyline => l.spec.amp * self.height * l.fs * 3.6 + 40.0,
            _ => l.spec.amp * self.height * l.fs + 150.0,
        };
        let top = if w == Which::Sky { -self.lift } else { (-self.lift).max(l.base_y - reach) };
        let later: Vec<&Layer> = self.later_of(w).into_iter().filter(|o| o.haze == 0.0 && o.spec.kind != LayerKind::Stems).collect();
        let front = matches!(w, Which::Layer(k) if k >= self.n_back);
        let cell = f64::from(l.cell);
        let mut bottom = self.height + self.tail;
        if w != Which::Sky && l.base_y.is_finite() {
            // Land that comes after covers it from its own ridge down: the highest of those bases is where this one stops being seen.
            let mut cut = f64::MAX;
            for o in &later {
                cut = cut.min(o.base_y);
            }
            if !self.ground_first && self.ground_spec.is_some() && !front {
                cut = cut.min(self.ground_y);
            }
            if cut < f64::MAX / 2.0 {
                bottom = bottom.min(cut + 2.0 * cell);
            }
        } else if w == Which::Sky {
            let mut cut = self.ground_y;
            for o in &later {
                cut = cut.min(o.base_y);
            }
            if cut < 1e8 {
                bottom = bottom.min(cut + 2.0 * cell);
            }
        }
        (top, (top + cell).max(bottom))
    }

    /// A layer as its strip holds it (Kotlin `renderStrip` into `GlyphLayerStrips`): the rows of its band, its columns and a margin,
    /// what is hidden by what comes after (the ground included, for the near land too), the mist and the lamps under it, at the same
    /// whole-cell position as the whole picture would put it. Android's strip is also a bitmap only as tall as the band; that edge is
    /// not drawn here: below it the next plane or the ground paints over every block, so the picture is the same, and every
    /// instruction stays on the whole-point grid.
    pub(super) fn emit_strip(&self, ctx: &Ctx, sink: &mut dyn Sink, p: &mut Probe, w: Which) {
        let theme = &ctx.world.theme;
        let l = self.layer(w);
        let band = self.strip_band(w);
        let later = self.later_of(w);
        let ground_first = if w == Which::Sky { None } else { Some(self.ground_first) };
        let limit = self.hidden_below(l, &later, ground_first);
        let deep_mist = theme.deep
            && match w {
                Which::Sky => false,
                Which::Layer(k) if k < self.n_back => k + 1 < self.n_back,
                Which::Layer(_) => self.n_back > 0,
            };
        let cell = f64::from(l.cell);
        let first = (band.0 / cell).floor() as i32;
        let last = (band.1 / cell).ceil() as i32;
        let cols = (self.width / cell).ceil() as i32 + STRIP_MARGIN_CELLS;
        let blocks = (cols.max(0) as usize).saturating_mul(l.m.max(1) as usize).min(l.n);
        let (b0, b1) = self.window_blocks(l, 32.0);
        if deep_mist {
            self.mist(ctx.world, sink, ctx.c, l, b0, b1.min(blocks));
        }
        if theme.night() {
            self.lamp_glow(ctx.world, sink, ctx.c, l, b0, b1.min(blocks));
        }
        let pass = LayerPass { is_sky: w == Which::Sky, cover: w != Which::Sky, row_limit: Some(&limit), col_to: Some(cols), rows: Some((first, last)) };
        self.draw_layer(ctx, sink, p, l, &pass);
    }
}
