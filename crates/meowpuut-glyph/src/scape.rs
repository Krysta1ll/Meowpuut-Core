//! The picture itself (Kotlin `GlyphScape`): layers of land, far to near, each
//! set in its own size of type on its own grid, then the ground, the sky and the
//! air. Far things first, small and thin; near things last, large and heavy.
//!
//! A layer answers one block of its grid at a time with a density, or -1 for "not
//! here"; a cell is a square of blocks (two to a side in the first-version
//! picture; with depth a block is one fine pixel of [`FINE`] points), and is
//! either mosaic (outlines and heavy tones) or one glyph. Nothing here knows the
//! screen: it draws into a [`Sink`]. The depth passes are in `scape/depth.rs`.
//!
//! The arithmetic is the Kotlin engine's, operation for operation, including
//! where it keeps a value in single precision (the ridges, the trees, the
//! landmarks), so that the parity sums match.

mod depth;

pub use depth::{GroundGeometry, Which};

use crate::earth;
use crate::fore;
use crate::night;
use crate::noise::{bayer, fbm1, floor_div, h2, modf, modi, n1, n2, q, round};
use crate::pools::{self, Pools};
use crate::scenes::{self, DiscSpec, Framing, GroundKind, GroundSpec, LandShape, LayerKind, LayerSpec, SceneSpec, TreeKind, SKY_LAYER};
use crate::seam::{self, SeamSpec, SpireSpec};
use crate::sink::Sink;
use crate::spectacle::{BirdCell, BirdDraw};
use crate::theme::{Colors, Layout, Theme};
use crate::world::{World, FORM, STEP_UNITS};

/// The picture fades out over this many points at the bottom edge.
pub const FADE: f64 = 46.0;
/// Where the cats' ridge lies on the prototype's keyboard, in points.
pub const PROTOTYPE_RIDGE: f64 = 149.0;
/// The skyline framing's ridge is never higher than this: the cats stand on it and are thirty points tall.
pub const MIN_SKYLINE_RIDGE: f64 = 46.0;
/// The weight of the type, but where the near ground sets it heavier.
pub const REGULAR: u16 = 400;
/// Cells a layer's strip is laid out beyond the picture on the right (with depth).
pub const STRIP_MARGIN_CELLS: i32 = 6;
/// The pixel of the picture, in points, with depth.
pub const FINE: f64 = 2.0;
/// How far outside the picture (points) the sun's or moon's own points are still laid out, with depth.
pub const DISC_MARGIN: f64 = 256.0;
/// How far toward the paper the middle and the far planes go.
pub const AIR_MID: f64 = 0.14;
pub const AIR_FAR: f64 = 0.3;
/// The mist's height and strength between planes.
pub const MIST_HEIGHT: f64 = 26.0;
pub const MIST_SHARE: f64 = 0.8;
/// How much faster the ground's rows go by at the viewer's feet than at the horizon.
pub const GROUND_RUSH: f64 = 0.9;
/// On the ground: how much closer the type is set at the viewer's feet, how much thinner at the horizon.
pub const NEAR_CLOSE: f64 = 0.7;
pub const NEAR_FAR: f64 = 0.14;

/// What the cell being painted is made of: `m` blocks to a side; how pale its plane is and whether the outline in it holds its ink
/// better; whether it is pixels with no type; the weight of the type and how much closer it is set; at night the plane's body (a
/// screen of the night's air: a share and a colour), how dim its type is and a spark that stays bright; the flank of the hill it is on.
#[derive(Clone, Copy, Debug)]
struct Paint {
    m: i32,
    plane: f64,
    firm: bool,
    no_type: bool,
    weight: u16,
    dense: f64,
    night_body: f64,
    night_hue: u32,
    night_dim: f64,
    bright: bool,
    shade: f64,
}

const PAINT: Paint = Paint {
    m: 2,
    plane: 0.0,
    firm: false,
    no_type: false,
    weight: REGULAR,
    dense: 0.0,
    night_body: 0.0,
    night_hue: night::AIR,
    night_dim: 0.0,
    bright: false,
    shade: 0.0,
};

/// How a layer is drawn: the sky's sampler or the land's, whether it covers what is behind, the rows hidden by what comes after,
/// and (for a strip) how many columns and which rows.
struct LayerPass<'a> {
    is_sky: bool,
    cover: bool,
    row_limit: Option<&'a [i32]>,
    col_to: Option<i32>,
    rows: Option<(i32, i32)>,
}

/// The ink a cell is drawn in besides the plain ink.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Accent {
    None,
    Vermilion,
    Hue(u32),
}

/// One layer of the land as laid out for the world now.
#[derive(Clone, Debug)]
pub struct Layer {
    pub spec: &'static LayerSpec,
    /// The size of its type, in points.
    pub cell: i32,
    /// How many blocks wide it is laid out.
    pub n: usize,
    pub fs: f64,
    pub base_y: f64,
    /// The size of one block of the layer's grid, and how many make a side of a cell.
    pub sub: f64,
    pub m: i32,
    /// How far toward the paper this plane's ink goes (0 for the near ones, and without depth).
    pub air: f64,
    /// How many blocks into the world it has gone.
    pub off_i: i32,
    pub amp: f64,
    pub haze: f64,
    /// How many blocks a cell of a landmark's picture is.
    pub big: i32,
    pub trees: Option<TreeKind>,
    /// The seam: this layer's tallest summits (or towers) go on through the edge.
    pub spire: Option<SpireSpec>,
    /// The highest point (smallest y) this layer can answer "here" at.
    pub min_y: f64,
    pub sparse: f64,
    /// Where the land begins in each block's column (single precision, as the Kotlin engine keeps it).
    pub ridge: Vec<f32>,
    apex: Vec<f32>,
    cap_at: Vec<f32>,
    tree_y: Vec<f32>,
    tree_dx: Vec<i32>,
    tree_tall: Vec<f32>,
    mark_col: Vec<i32>,
    mark_top: Vec<f32>,
    mark_pat: Vec<Option<&'static [&'static str]>>,
}

impl Layer {
    fn new(spec: &'static LayerSpec, theme: &Theme, width: f64, fs: f64, base_y: f64) -> Self {
        let cell = theme.sized(spec.cell).max(1);
        let fine = theme.deep && cell % (FINE as i32) == 0;
        let sub = if fine { FINE } else { f64::from(cell) / 2.0 };
        let m = (f64::from(cell) / sub) as i32;
        let margin = if theme.deep { f64::from(STRIP_MARGIN_CELLS * cell) } else { 0.0 };
        let n = ((width + margin) / sub).ceil().max(0.0) as usize + 2 + if m > 2 { m as usize } else { 0 };
        let level = theme.lv();
        // planes: the near one as it is, the middle a little paler, the far one more
        let air = if !theme.deep || spec.pool == "dust" || spec.speed >= 0.45 {
            0.0
        } else if spec.speed >= 0.15 {
            AIR_MID
        } else {
            AIR_FAR
        };
        Self {
            spec,
            cell,
            n,
            fs,
            base_y,
            sub,
            m,
            air,
            off_i: 0,
            amp: spec.amp,
            haze: spec.haze,
            big: if level >= 2 || theme.deep { 2 } else { 1 },
            trees: spec.trees,
            spire: None,
            min_y: -1e9,
            sparse: if spec.sparse != 0.0 { spec.sparse - 0.04 * (level as f64 - 2.0) } else { 0.0 },
            ridge: vec![0.0; n],
            apex: vec![0.0; n],
            cap_at: vec![0.0; n],
            tree_y: vec![0.0; n],
            tree_dx: vec![0; n],
            tree_tall: vec![0.0; n],
            mark_col: vec![-1; n],
            mark_top: vec![0.0; n],
            mark_pat: vec![None; n],
        }
    }

    /// How large a cell of a landmark's picture is, in points.
    #[must_use]
    pub fn stamp(&self) -> f64 {
        self.sub * f64::from(self.big)
    }

    fn at(&self, i: i64) -> usize {
        i.clamp(0, self.n as i64 - 1) as usize
    }

    fn at_x(&self, x: f64) -> usize {
        self.at((x / self.sub).floor() as i64)
    }
}

/// What a sampler says besides the density.
#[derive(Clone, Copy, Debug)]
struct Probe {
    lit: bool,
    acc: bool,
    rim: bool,
    sign: Option<char>,
    /// A thing, not the ground: the mist round the keyboard's type does not thin it.
    hard: bool,
    /// Drawn in pixels, with no type among them (a crown of leaves, with depth).
    bare: bool,
    /// Which flank of a hill the block is on: toward 1 away from the light (shaded), toward -1 toward it (lit at night).
    shade: f64,
    prio: i32,
    pool: &'static str,
    ox: i32,
    /// The place's own ink for this block (ARGB), or 0 for the vermilion (when `acc`) or the ink.
    hue: u32,
}

impl Default for Probe {
    fn default() -> Self {
        Self { lit: false, acc: false, rim: false, sign: None, hard: false, bare: false, shade: 0.0, prio: 0, pool: "dust", ox: 0, hue: 0 }
    }
}

impl Probe {
    fn reset(&mut self) {
        self.lit = false;
        self.acc = false;
        self.rim = false;
        self.sign = None;
        self.prio = 0;
        self.hue = 0;
        self.hard = false;
        self.bare = false;
        self.shade = 0.0;
    }
}

/// A sun or moon, where it is and how large, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscInfo {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub sun: bool,
    pub earth: bool,
    pub hue: u32,
}

/// A sun or moon a view holds where it wants it, for one framing (see [`Scape::hold_disc`]): what it is (`spec`; its `x`
/// and `y` are not read), where its centre stands in points, and its size against the place's own (`scale`, as the
/// prototype's `discScale`: the radius is `spec.r × height × scale`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldDisc {
    pub spec: DiscSpec,
    pub x: f64,
    pub y: f64,
    pub scale: f64,
}

/// The bands of the picture that tear sideways in a glitch (y, height, shift), and the band that turns to its negative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tear {
    pub bands: Vec<(i32, i32, i32)>,
    pub negative_y: i32,
    pub negative_h: i32,
}

struct Ctx<'a> {
    world: &'a World,
    pools: &'a Pools,
    c: Colors,
}

/// What one cell of a grid is: where, in which type, and with what accent.
struct CellJob {
    x: f64,
    y: f64,
    cell: i32,
    part: &'static str,
    wx: i32,
    row: i32,
    seed: i32,
    cover: bool,
    accent: Accent,
    sign: Option<char>,
}

/// What laying out a layer needs to know of the picture.
#[derive(Clone, Copy)]
struct LandCtx {
    width: f64,
    height: f64,
    rows: bool,
    lift: f64,
    short: bool,
    clear_marks: Option<(f64, f64)>,
    level: usize,
    /// The poster and wide framings: the picture's own scale, which a lone cone's width follows (the prototype's
    /// `l.fs`); the keyboard's framings keep their fixed one.
    own_fs: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct QuietKey {
    enabled: bool,
    has_candidates: bool,
    label: Option<(u64, u64)>,
}

/// The picture of one place for one keyboard.
#[derive(Clone, Debug)]
pub struct Scape {
    width: f64,
    height: f64,
    layout: Layout,
    framing: Framing,
    lift: f64,
    inset: f64,
    tail: f64,
    disc_scale: f64,
    short: bool,
    formed: f64,
    seam_spec: Option<SeamSpec>,
    preset: &'static SceneSpec,
    fs: f64,
    fo: f64,
    /// Back (far to near as listed) then front: the prototype's `back` then `front`.
    layers: Vec<Layer>,
    n_back: usize,
    sky: Layer,
    walk: usize,
    ground_spec: Option<GroundSpec>,
    ground_y: f64,
    ground_first: bool,
    disc_x: Option<f64>,
    disc_y: f64,
    /// The disc a view holds in place of the place's own, until the next [`Scape::wear`].
    disc_held: Option<DiscSpec>,
    sun_side: i32,
    disc_late: bool,
    early: bool,
    ready: bool,
    rows_framing: bool,
    /// A stretch of the picture (left to right, in points) where the places' own stamps are left out: a festival stands there.
    pub clear_marks: Option<(f64, f64)>,
    quiet: Option<Vec<f32>>,
    qw: usize,
    qh: usize,
    quiet_key: Option<QuietKey>,
    /// Leave out what land drawn later hides (the picture is the same, the list shorter). Always so with depth.
    pub cull: bool,
    /// With depth, the land is laid in strips as Android lays it (`LAYER_STRIPS`, on as shipped): see [`Scape::strippable`].
    pub strips: bool,
    /// With depth, what is nearest is drawn as its own list ([`crate::Engine::draw_near`]), not into the picture (as shipped).
    pub live_near: bool,
    /// Debug and shots: hold what passes in front at this part of the width.
    pub fore_fix: Option<f64>,
    /// Debug and shots: leave out the corner.
    pub no_frame: bool,
    /// Only the cells of the land, the sky and the ground (and with depth the sky's light, the mist and the lamps) that
    /// touch this stretch of the picture (left, right, in points) are drawn, for a view that shows a long picture a tile
    /// at a time (the companion's 行旅): every cell is drawn exactly as it is without it, so tiles drawn with their own
    /// stretch meet without a seam. `None`: all of it.
    pub window: Option<(f64, f64)>,
    /// How far up from the bottom edge the rows and skyline framings fade out, in points, in place of [`FADE`] (the
    /// prototype's `fade` option: the companion's keyboard fades over 18). `None`: [`FADE`].
    pub fade: Option<f64>,
    /// The keyboard's calm (the prototype's `calm`, on for every keyboard and strip): off, the plain ground has its river
    /// (of fire where the place has lava), its long dark slabs and the dark mass in front, and a falling star crosses
    /// lower in the sky, as the pictures of the companion's pages draw them.
    pub calm: bool,
}

impl Default for Scape {
    fn default() -> Self {
        Self::new()
    }
}

impl Scape {
    /// The first place on the prototype's keyboard.
    #[must_use]
    pub fn new() -> Self {
        let theme = Theme::default();
        let layout = Layout::none();
        let sky = Layer::new(&SKY_LAYER, &theme, layout.width, 1.0, 0.0);
        let mut s = Self {
            width: layout.width,
            height: layout.height,
            layout: layout.clone(),
            framing: Framing::Rows,
            lift: 0.0,
            inset: 0.0,
            tail: 0.0,
            disc_scale: 1.0,
            short: false,
            formed: 1.0,
            seam_spec: None,
            preset: &scenes::ALL[0],
            fs: 1.0,
            fo: 0.0,
            layers: Vec::new(),
            n_back: 0,
            sky,
            walk: 0,
            ground_spec: None,
            ground_y: 1e9,
            ground_first: false,
            disc_x: None,
            disc_y: 0.0,
            disc_held: None,
            sun_side: 1,
            disc_late: false,
            early: false,
            ready: false,
            rows_framing: false,
            clear_marks: None,
            quiet: None,
            qw: 0,
            qh: 0,
            quiet_key: None,
            cull: false,
            strips: true,
            live_near: true,
            fore_fix: None,
            no_frame: false,
            window: None,
            fade: None,
            calm: true,
        };
        s.wear(&theme, 0, &layout);
        s
    }

    fn fy(&self, f: f64) -> f64 {
        (f * self.fs + self.fo) * self.height
    }

    fn land_ctx(&self, theme: &Theme) -> LandCtx {
        LandCtx {
            width: self.width,
            height: self.height,
            rows: self.framing == Framing::Rows,
            lift: self.lift,
            short: self.short,
            clear_marks: self.clear_marks,
            level: theme.lv(),
            own_fs: matches!(self.framing, Framing::Poster | Framing::Wide).then_some(self.fs),
        }
    }

    // ---- what the views and the tests look at ------------------------------------------------

    /// The layers far to near as listed by the place: its `back`, then its `front` (the prototype's order).
    #[must_use]
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// The sky's own layer.
    #[must_use]
    pub fn sky_layer(&self) -> &Layer {
        &self.sky
    }

    /// The place being drawn.
    #[must_use]
    pub fn preset(&self) -> &'static SceneSpec {
        self.preset
    }

    #[must_use]
    pub fn scene_name(&self) -> &'static str {
        self.preset.name
    }

    #[must_use]
    pub fn width(&self) -> f64 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> f64 {
        self.height
    }

    /// The layout the place was framed for (sanitized).
    #[must_use]
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The strip above the keyboard the picture also paints.
    #[must_use]
    pub fn lift(&self) -> f64 {
        self.lift
    }

    /// The sky inside the keyboard the seam thins into.
    #[must_use]
    pub fn inset(&self) -> f64 {
        self.inset
    }

    /// How far the picture had come at the last [`Scape::prepare`].
    #[must_use]
    pub fn formed(&self) -> f64 {
        self.formed
    }

    /// Set once the first frame has been prepared: the ridge the cats walk on is known.
    #[must_use]
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Whether the place is framed in rows (the cats between the first two rows of keys).
    #[must_use]
    pub fn rows_framing(&self) -> bool {
        self.rows_framing
    }

    /// How far the sky has drifted, in its blocks.
    #[must_use]
    pub fn sky_offset(&self) -> i32 {
        self.sky.off_i
    }

    /// Where the ground begins (1e9 when the place has none).
    #[must_use]
    pub fn ground_top(&self) -> f64 {
        self.ground_y
    }

    /// The ground the place has in this framing.
    #[must_use]
    pub fn ground_spec(&self) -> Option<GroundSpec> {
        self.ground_spec
    }

    /// Where the disc stands: x (none when the place has none) and y.
    #[must_use]
    pub fn disc_place(&self) -> (Option<f64>, f64) {
        (self.disc_x, self.disc_y)
    }

    /// The sun or moon the picture has: the one a view holds ([`Scape::hold_disc`]), else the place's own.
    #[must_use]
    pub fn disc_spec(&self) -> Option<DiscSpec> {
        self.disc_held.or(self.preset.sky.disc)
    }

    /// Holds the sun or moon where a view wants it until the next [`Scape::wear`] (the prototype's strip: a sun behind
    /// the selected candidate, drawn late, behind the land the cats walk on, the light from the right). A centre or a
    /// scale that is not a finite number leaves the disc as it was.
    pub fn hold_disc(&mut self, held: HeldDisc) {
        if !(held.x.is_finite() && held.y.is_finite() && held.scale.is_finite()) {
            return;
        }
        let x = held.x.clamp(-4.0 * crate::theme::MAX_EXTENT, 4.0 * crate::theme::MAX_EXTENT);
        let y = held.y.clamp(-4.0 * crate::theme::MAX_EXTENT, 4.0 * crate::theme::MAX_EXTENT);
        self.disc_held = Some(held.spec);
        self.disc_x = Some(x);
        self.disc_y = y;
        self.disc_scale = held.scale.clamp(0.0, 64.0);
        self.disc_late = true;
        self.early = false;
        self.sun_side = 1;
    }

    /// Moves the sun or moon of the place to height `y` (points), where it stays until the next [`Scape::wear`] (the
    /// prototype's `skyDisc`: a tall picture keeps its sun near the top instead of where the framing puts it). A `y`
    /// that is not a finite number changes nothing.
    pub fn set_disc_y(&mut self, y: f64) {
        if y.is_finite() {
            self.disc_y = y.clamp(-4.0 * crate::theme::MAX_EXTENT, 4.0 * crate::theme::MAX_EXTENT);
        }
    }

    /// Moves the sun or moon of the place across to `x` (points), or takes it out of the sky (`None`), until the next
    /// [`Scape::wear`] (the prototype's `S.discX`: the guide's dark steps have no sun, later ones put it where they want
    /// it). An `x` that is not a finite number takes it out.
    pub fn set_disc_x(&mut self, x: Option<f64>) {
        self.disc_x = x.filter(|v| v.is_finite()).map(|v| v.clamp(-4.0 * crate::theme::MAX_EXTENT, 4.0 * crate::theme::MAX_EXTENT));
    }

    /// Sets how many blocks of its grid a cell of a landmark's picture is, on every layer, until the next
    /// [`Scape::wear`] (the prototype's small pictures set `l.big = 1`: landmarks at the size of the type's grid).
    pub fn set_landmark_size(&mut self, big: i32) {
        for l in &mut self.layers {
            l.big = big.clamp(1, 8);
        }
    }

    /// The columns of a grid of `size` points that [`Scape::window`] lets through, and one more each side (a glyph is
    /// nudged a little off its cell): from, to (exclusive).
    fn window_cols(&self, size: f64) -> (i32, i32) {
        match self.window {
            Some((a, b)) if a.is_finite() && b.is_finite() && size > 0.0 => {
                // a cell's type can lean a little into the next cell: one cell more each side
                (((a / size).floor() - 1.0).clamp(0.0, f64::from(i32::MAX)) as i32, ((b / size).ceil() + 1.0).clamp(0.0, f64::from(i32::MAX)) as i32)
            }
            _ => (0, i32::MAX),
        }
    }

    /// The stretch [`Scape::window`] lets through, `margin` points wider each side, within the picture: from, to.
    pub(crate) fn window_x(&self, margin: f64) -> (f64, f64) {
        match self.window {
            Some((a, b)) if a.is_finite() && b.is_finite() => ((a - margin).max(0.0), (b + margin).min(self.width)),
            _ => (0.0, self.width),
        }
    }

    /// The blocks of `l`'s grid [`Scape::window`] lets through, `margin` points wider each side: from, to.
    pub(crate) fn window_blocks(&self, l: &Layer, margin: f64) -> (usize, usize) {
        match self.window {
            Some((a, b)) if a.is_finite() && b.is_finite() && l.sub > 0.0 => {
                (((a - margin) / l.sub).floor().clamp(0.0, 1e9) as usize, ((b + margin) / l.sub).ceil().clamp(0.0, 1e9) as usize)
            }
            _ => (0, usize::MAX),
        }
    }

    /// Which way the light comes from: -1 from the left, 1 from the right.
    #[must_use]
    pub fn light_side(&self) -> i32 {
        self.sun_side
    }

    /// Where the ridge the cats walk on is at `x`.
    #[must_use]
    pub fn ridge_at(&self, x: f64) -> f64 {
        let l = &self.layers[self.walk];
        f64::from(l.ridge[l.at_x(x)])
    }

    /// The sun or moon the views cut their type out of, or `None` when the place has none.
    #[must_use]
    pub fn disc(&self, dark: bool) -> Option<DiscInfo> {
        let x = self.disc_x?;
        let d = self.disc_spec()?;
        Some(DiscInfo { x, y: self.disc_y, r: d.r * self.height * self.disc_scale, sun: d.sun, earth: d.earth, hue: hue(d.hue, dark) })
    }

    /// The density layer `k` answers at block `i`, height `py` (-1 is "not here").
    #[must_use]
    pub fn sample_layer(&self, world: &World, k: usize, i: usize, py: f64) -> f64 {
        let Some(l) = self.layers.get(k) else { return -1.0 };
        if i >= l.n {
            return -1.0;
        }
        let mut p = Probe::default();
        self.sample(world, l, i, py, &mut p)
    }

    /// The density the sky answers at block `i`, height `py`.
    #[must_use]
    pub fn sample_sky(&self, world: &World, i: usize, py: f64) -> f64 {
        if i >= self.sky.n {
            return -1.0;
        }
        let mut p = Probe::default();
        self.sky_sample(world, &self.sky, i, py, &mut p)
    }

    /// The density the ground answers at `ux` (its own world, in points), pattern row `row`,
    /// `g` (0 at the horizon, 1 at the bottom) and picture x `px`; `None` without a ground.
    #[must_use]
    pub fn sample_ground(&self, world: &World, ux: f64, row: i32, g: f64, px: f64) -> Option<f64> {
        let spec = self.ground_spec?;
        let mut p = Probe::default();
        Some(self.ground(world, &spec, ux, row, g, px, None, &mut p))
    }

    // ---- framing -----------------------------------------------------------------------------

    /// Frames place `index` for `layout`. The keyboard frames each place the way that shows what it is:
    /// * rows: the ridge the cats walk on lies in the gap between the first two rows of keys, and the
    ///   mountains or the town stand full height behind the first row and the candidates;
    /// * skyline: the ridge is at the very top and the ground runs the whole height below it.
    ///
    /// A single row of keys leaves no gap, so every place takes the skyline framing then.
    pub fn wear(&mut self, theme: &Theme, index: usize, layout: &Layout) {
        let layout = layout.sanitized();
        self.width = layout.width;
        self.height = layout.height;
        self.lift = layout.lift;
        self.inset = layout.inset;
        self.tail = layout.tail;
        let p = scenes::scene(index);
        self.preset = p;
        let wanted = p.kb.unwrap_or(Framing::Skyline);
        self.framing = if layout.poster.is_some() {
            Framing::Poster
        } else if layout.wide {
            Framing::Wide
        } else if wanted == Framing::Rows && !layout.rows() {
            Framing::Skyline
        } else {
            wanted
        };
        self.rows_framing = self.framing == Framing::Rows;
        let all: Vec<&'static LayerSpec> = p.front.iter().chain(p.back).collect();
        let walk_spec: &'static LayerSpec = all.get(p.walk).or(all.first()).copied().unwrap_or(&SKY_LAYER);
        let poster = layout.poster.filter(|_| self.framing == Framing::Poster);
        let ridge = if let Some(po) = poster {
            po.ridge
        } else if self.framing == Framing::Rows && layout.rows_ridge > 0.0 {
            layout.rows_ridge
        } else if self.framing == Framing::Rows {
            layout.lane_feet(0).unwrap_or(150.0) - 2.0
        } else if layout.horizon > 0.0 {
            layout.horizon
        } else {
            (layout.bar_top + 6.0).max(layout.skyline_floor)
        };
        // The prototype's keyboard has about thirty points more sky above its cats than a phone's candidate bar leaves:
        // where the ridge is lower than that, the tall places are drawn a little lower and smaller.
        self.short = self.framing == Framing::Rows && ridge < PROTOTYPE_RIDGE - 10.0;
        self.fs = if self.framing == Framing::Wide {
            1.0
        } else if let Some(po) = poster {
            po.fs
        } else {
            (if self.framing == Framing::Rows { 0.62 } else { 0.22 }) * if self.short { p.fit } else { 1.0 }
        };
        self.disc_scale = if let Some(po) = poster {
            po.disc
        } else if self.short {
            p.disc_fit
        } else {
            1.0
        };
        self.fo = if self.framing == Framing::Wide { 0.0 } else { ridge / self.height - walk_spec.base * self.fs };
        let make = |s: &Self, spec: &'static LayerSpec| Layer::new(spec, theme, s.width, s.fs, s.fy(spec.base));
        let front: Vec<Layer> = p.front.iter().map(|l| make(self, l)).collect();
        let back: Vec<Layer> = p.back.iter().map(|l| make(self, l)).collect();
        self.sky = make(self, &SKY_LAYER);
        self.n_back = back.len();
        let n_front = front.len();
        self.walk = if p.walk < n_front { self.n_back + p.walk } else { p.walk - n_front };
        self.layers = back;
        self.layers.extend(front);
        if self.layers.is_empty() {
            // (every place has land; a place without would walk on a flat ridge of the sky's)
            self.layers.push(make(self, &SKY_LAYER));
        }
        self.walk = self.walk.min(self.layers.len() - 1);
        let walk = self.walk;
        let unit = self.height * self.fs;
        match self.framing {
            Framing::Skyline => {
                for k in 0..self.n_back {
                    let l = &mut self.layers[k];
                    if l.amp != 0.0 {
                        l.amp *= 0.5;
                    }
                    if k != walk {
                        l.trees = None;
                    }
                }
                let w = &mut self.layers[walk];
                if walk >= self.n_back {
                    w.amp *= 0.5;
                }
                w.haze = 0.4;
                w.big = 1;
            }
            Framing::Rows => {
                let w = &mut self.layers[walk];
                w.amp = 6.0 / unit;
                w.haze = 16.0 / unit;
                w.big = 1;
            }
            Framing::Poster => self.layers[walk].haze = 0.4,
            Framing::Wide => {}
        }
        let spec = if self.framing == Framing::Wide { p.ground } else { p.kb_ground.or(p.ground) };
        self.ground_spec = spec;
        self.ground_y = match spec {
            None => 1e9,
            Some(g) if self.framing == Framing::Wide => q(self.fy(g.top), 4.0),
            Some(_) => q(self.fy(walk_spec.base) + if self.framing == Framing::Rows { 6.0 } else { 10.0 }, 4.0),
        };
        self.ground_first = matches!(self.framing, Framing::Rows | Framing::Poster) && p.kb_first;
        let disc = p.sky.disc;
        let r = disc.map_or(0.0, |d| d.r * self.height);
        self.disc_x = disc.map(|d| (if self.short && p.disc_kb_x > 0.0 { p.disc_kb_x } else { d.x }) * self.width);
        self.disc_y = match disc {
            None => 0.0,
            Some(d) if d.crescent && self.framing != Framing::Wide => 14.0,
            Some(d) if self.framing == Framing::Poster => self.fy(walk_spec.base) + r * self.disc_scale * if d.r >= 0.25 { 0.45 } else { -0.15 },
            Some(d) if self.framing == Framing::Skyline => self.fy(walk_spec.base) + r * if d.r >= 0.25 { 0.58 } else { 0.2 },
            Some(d) => {
                if self.short {
                    // on a phone the sun of a place framed in rows stays whole (the strip above counts as picture)
                    self.fy(d.y).max(r + 4.0 - self.lift)
                } else {
                    self.fy(d.y)
                }
            }
        };
        self.sun_side = if disc.is_some_and(|d| d.x < 0.5) { -1 } else { 1 };
        self.early = disc.is_some_and(|d| d.earth);
        self.disc_late = matches!(self.framing, Framing::Skyline | Framing::Poster) || self.early;
        self.disc_held = None;
        // The seam: each place meets what is above it in its own way. The safe drawing has none of it.
        self.seam_spec = if self.lift > 0.0 || self.inset > 0.0 { seam::seam_of(p.name) } else { None };
        if let Some(z) = self.seam_spec {
            if !theme.opaque {
                if let Some(sp) = z.spire {
                    if sp.back < self.n_back {
                        self.layers[sp.back].spire = Some(sp);
                    }
                }
                if z.rise != 0.0 && self.disc_x.is_some() {
                    self.disc_y -= z.rise.min(self.lift);
                }
                // Nothing is added above: the new moon is a little smaller, and whole.
                if self.inset != 0.0 && self.disc_x.is_some() && disc.is_some_and(|d| d.crescent) {
                    self.disc_scale = 0.8;
                    self.disc_y = 19.0;
                }
            }
        }
        self.layout = layout;
        self.ready = false;
        self.quiet_key = None;
    }

    // ---- the keyboard's own type thins the land beneath it ---------------------------------------

    /// A thin band of mist lies along each row of keys and, while there are candidates, along the bar;
    /// its edge wanders. `label` (left, right) is the bar's label, which the land thins round too.
    pub fn hush(&mut self, has_candidates: bool, enabled: bool, label: Option<(f64, f64)>) {
        let key = QuietKey { enabled, has_candidates, label: label.map(|(a, b)| (a.to_bits(), b.to_bits())) };
        if self.quiet_key == Some(key) {
            return;
        }
        self.quiet_key = Some(key);
        if !enabled {
            self.quiet = None;
            return;
        }
        let mw = (self.width / 2.0).ceil() as usize + 8;
        let mh = ((self.height + self.tail) / 2.0).ceil() as usize + 8;
        let mut m = vec![1.0f32; mw * mh];
        let (mwi, mhi) = (mw as i32, mh as i32);
        let mut band = |cy: f64, half: f64, low: f64| {
            let seed = cy as i32;
            for x in 0..mw {
                let mid = cy + (n1(x as f64 * 0.045, seed) - 0.5) * 7.0;
                let reach = half + (n1(x as f64 * 0.07, seed.wrapping_add(9)) - 0.5) * 5.0;
                let lo = ((mid - reach - 10.0) / 2.0).floor() as i32;
                let hi = ((mid + reach + 10.0) / 2.0).ceil() as i32;
                for y in lo.max(0)..=hi.min(mhi - 1) {
                    let dist = ((f64::from(y) * 2.0 + 1.0 - mid).abs() - reach).max(0.0);
                    let value = if dist >= 9.0 { 1.0 } else { low + (1.0 - low) * (dist / 9.0).powf(1.4) };
                    let at = y as usize * mw + x;
                    if value < f64::from(m[at]) {
                        m[at] = value as f32;
                    }
                }
            }
        };
        for &c in &self.layout.row_centers {
            band(c, 4.0, 0.62);
        }
        if has_candidates {
            band(self.layout.bar_mid, 8.0, 0.3);
        }
        // The bar's label (the input mode) is read like a candidate: the land thins round it.
        if let Some((left, right)) = label {
            let bar = self.layout.bar_mid;
            let xc = (left + right) / 2.0;
            let hw = (right - left) / 2.0;
            for y in (((bar - 22.0) / 2.0).floor() as i32).max(0)..=(((bar + 22.0) / 2.0).ceil() as i32).min(mhi - 1) {
                for x in (((xc - hw - 22.0) / 2.0).floor() as i32).max(0)..=(((xc + hw + 22.0) / 2.0).ceil() as i32).min(mwi - 1) {
                    let dx = ((f64::from(x) * 2.0 + 1.0 - xc).abs() - hw - 3.0).max(0.0);
                    let dy = ((f64::from(y) * 2.0 + 1.0 - bar).abs() - 9.0).max(0.0);
                    let dist = dx.hypot(dy);
                    let value = if dist >= 12.0 { 1.0 } else { 0.15 + 0.85 * (dist / 12.0).powf(1.4) };
                    let at = y as usize * mw + x as usize;
                    if value < f64::from(m[at]) {
                        m[at] = value as f32;
                    }
                }
            }
        }
        self.quiet = Some(m);
        self.qw = mw;
        self.qh = mh;
    }

    /// A view's own mist round its type in place of the keyboard's ([`Scape::hush`]): `mask` holds a value 0..1 for each
    /// block of two points, `width` blocks a row, row by row from the top (the prototype's `S.quiet`). A mask shorter than
    /// `width × height` (or empty) is no mist at all. It lasts until the next `hush`.
    pub fn set_quiet(&mut self, mask: Vec<f32>, width: usize, height: usize) {
        let ok = width > 0 && height > 0 && width.checked_mul(height).is_some_and(|n| n <= mask.len());
        self.quiet = if ok { Some(mask) } else { None };
        self.qw = width;
        self.qh = height;
        self.quiet_key = None;
    }

    // ---- one frame ------------------------------------------------------------------------------

    /// Works out where the land lies for the world as it is now: the ridge the cats walk on, the sky's drift.
    pub fn prepare(&mut self, world: &World) {
        let p = world.run();
        self.formed = world.formed();
        let ctx = self.land_ctx(&world.theme);
        for l in &mut self.layers {
            l.off_i = ((p * l.spec.speed * 8.0 / f64::from(l.cell)).floor() as i32).wrapping_mul(l.m);
            match l.spec.kind {
                LayerKind::Land => prepare_land(l, &ctx),
                LayerKind::Skyline => prepare_skyline(l, &ctx),
                LayerKind::Stems => {}
            }
        }
        let sky = &mut self.sky;
        sky.off_i = ((p * sky.spec.speed * 8.0 / f64::from(sky.cell)).floor() as i32).wrapping_mul(sky.m);
        if world.theme.lv() == 3 && !world.theme.still {
            sky.off_i = sky.off_i.wrapping_add(sky.m.wrapping_mul(world.epoch / 5)); // the sky drifts by itself
        }
        self.ready = true;
    }

    /// The whole picture behind the keys: the paper, the sky, the land far to near, the ground,
    /// the seam and the air (and with depth: the sky's light, the mist between planes, the lamps
    /// and the shadows). Prepares the frame first.
    pub fn draw(&mut self, world: &World, pools: &Pools, sink: &mut dyn Sink, colors: Colors) {
        self.prepare(world);
        let theme = &world.theme;
        let ctx = Ctx { world, pools, c: colors };
        let mut p = Probe::default();
        let (deep, night, light) = (theme.deep, theme.night(), theme.light());
        let cull = self.cull || deep;
        let strips = self.strippable(theme);
        // The paper lies over the strip above the keyboard too, when there is one.
        sink.rect(0.0, -self.lift, self.width, self.height + self.tail + self.lift, colors.paper);
        if night {
            self.night_sky(world, sink, colors); // the night's glow, under the stars and everything
        } else if light && !theme.dark {
            self.day_sky(sink, colors); // by day, a gradation: blue along the top, the sun's colour over a low horizon
        }
        if strips.contains(&Which::Sky) {
            self.emit_strip(&ctx, sink, &mut p, Which::Sky);
        } else {
            let limit = if cull {
                let all: Vec<&Layer> = self.layers.iter().collect();
                Some(self.hidden_below(&self.sky, &all, None))
            } else {
                None
            };
            let pass = LayerPass { is_sky: true, cover: false, row_limit: limit.as_deref(), col_to: None, rows: None };
            self.draw_layer(&ctx, sink, &mut p, &self.sky, &pass);
        }
        if self.early {
            self.draw_disc(&ctx, sink); // the Earth stands behind everything
        }
        if self.ground_first {
            self.draw_ground(&ctx, sink, &mut p); // where the land in front of the ground is what matters: bamboo
        }
        for i in (0..self.n_back).rev() {
            let l = &self.layers[i];
            if self.disc_late && !self.early && i == self.walk {
                self.draw_disc(&ctx, sink);
            }
            if strips.contains(&Which::Layer(i)) {
                self.emit_strip(&ctx, sink, &mut p, Which::Layer(i));
            } else {
                let (b0, b1) = self.window_blocks(l, 32.0);
                if deep && i + 1 < self.n_back {
                    self.mist(world, sink, colors, l, b0, b1);
                }
                if night {
                    self.lamp_glow(world, sink, colors, l, b0, b1);
                }
                let limit = if cull {
                    let later: Vec<&Layer> = self.layers[self.n_back..].iter().chain(&self.layers[..i]).collect();
                    Some(self.hidden_below(l, &later, Some(self.ground_first)))
                } else {
                    None
                };
                let pass = LayerPass { is_sky: false, cover: true, row_limit: limit.as_deref(), col_to: None, rows: None };
                self.draw_layer(&ctx, sink, &mut p, l, &pass);
            }
            if light && i == self.walk {
                self.cast_shadows(sink, colors, theme.dark, l);
            }
        }
        if self.disc_late && !self.early && self.walk >= self.n_back {
            self.draw_disc(&ctx, sink);
        }
        if !self.ground_first {
            self.draw_ground(&ctx, sink, &mut p);
        }
        for i in (self.n_back..self.layers.len()).rev() {
            let l = &self.layers[i];
            if strips.contains(&Which::Layer(i)) {
                self.emit_strip(&ctx, sink, &mut p, Which::Layer(i));
            } else {
                let (b0, b1) = self.window_blocks(l, 32.0);
                if deep && self.n_back > 0 {
                    self.mist(world, sink, colors, l, b0, b1);
                }
                if night {
                    self.lamp_glow(world, sink, colors, l, b0, b1);
                }
                let pass = LayerPass { is_sky: false, cover: true, row_limit: None, col_to: None, rows: None };
                self.draw_layer(&ctx, sink, &mut p, l, &pass);
            }
            if light {
                self.cast_shadows(sink, colors, theme.dark, l);
            }
        }
        self.draw_seam(world, sink, colors);
        self.draw_air(&ctx, sink);
        sink.layer_end();
        if deep && !theme.opaque && !self.live_near {
            self.draw_near(world, sink, colors, false);
        }
    }

    /// The glitch's bands, for the screen to apply to what has been drawn.
    #[must_use]
    pub fn tear(&self, world: &World) -> Option<Tear> {
        if world.tick >= world.glitch {
            return None;
        }
        let t = world.tick;
        let bands = (0..4)
            .map(|k| ((h2(t, k * 3 + 1) * self.height) as i32, (4.0 + h2(t, k * 3 + 2) * 22.0) as i32, round((h2(t, k * 3 + 3) - 0.5) * 64.0)))
            .collect();
        Some(Tear { bands, negative_y: (h2(t, 41) * self.height) as i32, negative_h: (6.0 + h2(t, 42) * 16.0) as i32 })
    }

    // ---- the places' own inks -----------------------------------------------------------------

    /// The place's ink for `key` ("grass", "leaf"...), set on the block being asked about; whether it has one.
    fn tint(&self, dark: bool, key: &str, p: &mut Probe) -> bool {
        let v = hue(self.preset.tint_of(key).and_then(|l| l.first().copied()), dark);
        if v == 0 {
            return false;
        }
        p.acc = true;
        p.hue = v;
        true
    }

    // ---- the samplers -------------------------------------------------------------------------

    fn sample(&self, world: &World, l: &Layer, i: usize, py: f64, p: &mut Probe) -> f64 {
        match l.spec.kind {
            LayerKind::Land => self.sample_land(world, l, i, py, p),
            LayerKind::Skyline => self.sample_skyline(world, l, i, py, p),
            LayerKind::Stems => self.sample_stems(world, l, i, py, p),
        }
    }

    fn sample_land(&self, world: &World, l: &Layer, i: usize, py: f64, p: &mut Probe) -> f64 {
        let dark = world.theme.dark;
        let night = world.theme.night();
        let s = l.spec;
        let top = f64::from(l.ridge[i]);
        let u = f64::from(l.cell) / 8.0;
        let ii = i as i32;
        p.pool = s.pool;
        p.ox = ii.wrapping_add(l.off_i);
        if s.marks.is_some() && l.mark_col[i] >= 0 {
            if let Some(pat) = l.mark_pat[i] {
                let row = ((py - f64::from(l.mark_top[i])) / l.stamp()).floor() as i32;
                let mc = l.mark_col[i];
                let cell_at = |r: i32, k: i32| -> u8 {
                    if r < 0 || k < 0 {
                        return b'.';
                    }
                    pat.get(r as usize).and_then(|line| line.as_bytes().get(k as usize)).copied().unwrap_or(b'.')
                };
                let ch = cell_at(row, mc);
                p.hard = true; // a landmark is a thing: the mist round the keyboard's type does not thin it
                if ch == b'X' {
                    p.prio = 3;
                    if dark {
                        // at night a solid stamp is dark: only its outline is drawn
                        let on = |r: i32, k: i32| cell_at(r, k) != b'.';
                        p.rim = !(on(row - 1, mc) && on(row + 1, mc) && on(row, mc - 1) && on(row, mc + 1));
                    }
                    return 1.0;
                }
                if ch == b'R' {
                    p.prio = 3;
                    p.lit = true;
                    p.acc = true;
                    return 1.0;
                }
                let own = match ch {
                    b'G' => Some("green"),
                    b'Y' => Some("gold"),
                    b'B' => Some("blue"),
                    b'P' => Some("pink"),
                    b'O' => Some("orange"),
                    b'C' => Some("cyan"),
                    b'M' => Some("magenta"),
                    _ => None,
                };
                if own.is_some() {
                    p.prio = 3;
                    p.lit = true;
                    p.hue = hue(own, dark);
                    p.acc = p.hue != 0 || matches!(ch, b'M' | b'C' | b'P');
                    return 1.0;
                }
                if ch == b'o' {
                    p.prio = 3;
                    if dark {
                        p.lit = true;
                        return 1.0;
                    }
                    return 0.01;
                }
                p.hard = false;
            }
        }
        if let Some(trees) = l.trees {
            if l.tree_y[i] < 1e8 && py < top {
                let dx = f64::from(l.tree_dx[i]) * l.sub / u;
                let dy = (py - f64::from(l.tree_y[i])) / u;
                let tall: f32 = l.tree_tall[i];
                if trees == TreeKind::Pine {
                    let h = dy + f64::from(12.0f32 * tall);
                    if h >= 0.0 && dy < 12.0 && dx.abs() <= h * 0.36 + 1.0 {
                        if self.tint(dark, "pine", p) {
                            p.lit = true;
                        }
                        return 1.0;
                    }
                    if dx == 0.0 && dy >= 12.0 {
                        return 1.0;
                    }
                } else {
                    let rr = dx * dx + dy * dy;
                    let bloom = matches!(trees, TreeKind::Sakura | TreeKind::Maple); // these two are all colour
                    let bloom_name = || if trees == TreeKind::Sakura { "pink" } else { ["", "orange", "gold"][(((tall - 1.0) * 3.0).floor() as i32).clamp(0, 2) as usize] };
                    if world.theme.deep {
                        // a crown in pixels, not in type: clumps of a few and a few alone, close in its heart, thinning to its edge
                        let edge = f64::from(81.0f32 + 30.0f32 * tall);
                        let trunk = if dx == 0.0 && dy > 0.0 { 1.0 } else { -1.0 };
                        if rr > edge {
                            return trunk;
                        }
                        let fx = ii.wrapping_add(l.off_i);
                        let fy = (py / l.sub).floor() as i32;
                        let heart = rr <= f64::from(26.0f32 + 10.0f32 * tall);
                        let close = if heart { 0.7 } else { 0.62 - 0.42 * rr / edge };
                        let on = n2(f64::from(fx) * 0.55, f64::from(fy) * 0.55, s.seed + 7) * 0.72 + h2(fx, fy.wrapping_add(s.seed).wrapping_add(303)) * 0.28 > 1.0 - close;
                        p.bare = true; // no type among them
                        if !on {
                            return trunk;
                        }
                        p.prio = 2;
                        if bloom {
                            p.acc = true;
                            p.lit = true;
                            p.hue = hue(Some(bloom_name()), dark);
                        } else if !heart && self.tint(dark, "leaf", p) {
                            p.lit = true;
                        }
                        return 1.0;
                    }
                    let petal = if bloom {
                        hue(Some(bloom_name()), dark)
                    } else {
                        0
                    };
                    if rr <= f64::from(26.0f32 + 10.0f32 * tall) {
                        // the heart of the crown is solid
                        if bloom {
                            p.acc = true;
                            p.lit = true;
                            p.hue = petal;
                            p.pool = "leaf";
                            p.prio = 2;
                            return 0.82;
                        }
                        return 1.0;
                    }
                    if rr <= f64::from(81.0f32 + 30.0f32 * tall) {
                        // round it, leaves
                        p.pool = "leaf";
                        p.prio = 2;
                        if bloom {
                            p.acc = true;
                            p.lit = true;
                            p.hue = petal;
                        } else {
                            self.tint(dark, "leaf", p);
                        }
                        return 0.55;
                    }
                    if dx == 0.0 && dy > 0.0 {
                        return 1.0;
                    }
                }
            }
        }
        if py < top {
            return -1.0;
        }
        let depth = py - top;
        if depth < l.sub {
            p.rim = true;
            if s.shape == LandShape::Cone {
                p.hard = true; // the one mountain keeps its outline through the mist
            }
            if s.lava && f64::from(l.apex[i].abs()) < 0.1 * s.spread * l.amp * self.height * l.fs {
                // the lip of the crater glows
                p.acc = true;
                p.lit = true;
                p.hue = hue(Some("gold"), dark);
            }
            if s.edge < 0.9 {
                // a far ridge is one stroke, and the stroke leans the way the ridge runs
                let lean = l.ridge[(i + 2).min(l.n - 1)] - l.ridge[i.saturating_sub(2)];
                let lean = f64::from(lean);
                p.pool = if lean < -l.sub * 0.6 {
                    "rise"
                } else if lean > l.sub * 0.6 {
                    "fall"
                } else {
                    "flat"
                };
                p.prio = 2;
            }
            return s.edge;
        }
        if s.lava {
            // what runs down from the crater: it winds, it thins, it cools at its ends
            let a = f64::from(l.apex[i]) / (depth + 6.0) * 3.0 + 0.22 * (depth * 0.085 + f64::from(s.seed)).sin();
            let n = round(a);
            let reach = (0.3 + 0.6 * h2(n, s.seed + 61)) * l.amp * self.height * l.fs;
            let off = (a - f64::from(n)).abs();
            if n.abs() <= 2 && h2(n, s.seed + 62) > 0.25 && depth < reach && off < 0.05 + 0.17 * (1.0 - depth / reach) {
                p.acc = true;
                p.lit = true;
                p.prio = 3;
                p.pool = "wave";
                p.hue = if depth > reach * 0.78 { 0 } else { hue(Some(if off < 0.06 { "gold" } else { "orange" }), dark) };
                return 0.92;
            }
        }
        if s.grass && depth < f64::from(l.cell) * 1.6 {
            p.pool = "grass";
            p.prio = 1;
            self.tint(dark, "grass", p);
            return s.tone * 0.75;
        }
        if s.cap != 0.0 && depth < f64::from(l.cap_at[i]) {
            // snow lies on the top of a peak (at night it is pale in the moon, a chequer)
            if night {
                p.acc = true;
                p.lit = true;
                p.hue = night::PALE;
                p.prio = 1;
                return if (ii.wrapping_add((py / l.sub).floor() as i32) & 1) != 0 { 0.96 } else { 0.02 };
            }
            return 0.02;
        }
        if s.shape == LandShape::Dunes && l.apex[i] != 0.0 && depth < (l.base_y - top) * 0.9 {
            // the short face of a dune is in its own shadow
            p.prio = 1;
            if night {
                p.acc = true;
                p.lit = true;
                p.hue = night::PALE;
            } else {
                inked(Some("ochre"), true, dark, p);
            }
            return if (((py / l.sub).floor() as i32).wrapping_add(ii) & 1) != 0 || depth < l.sub * 2.0 { 0.94 } else { 0.2 };
        }
        let mut d = s.tone * (0.35 + 0.65 * n2(f64::from(p.ox) * l.sub * 0.04, py * 0.11, s.seed));
        if s.shape != LandShape::Flat {
            // form: lit where the slope faces the light, dark where it turns away
            let lean = f64::from(l.ridge[(i + 4).min(l.n - 1)] - l.ridge[i.saturating_sub(4)]) / (8.0 * l.sub);
            let facing = (lean * f64::from(self.sun_side) * 1.5).clamp(-1.0, 1.0);
            let near = (1.0 - depth / (0.2 * self.height)).max(0.0);
            d *= 1.0 - (if facing > 0.0 { 0.7 } else { 0.95 }) * facing * near;
            if world.theme.light() {
                // which flank this is
                p.shade = if s.shape == LandShape::Cone {
                    if l.apex[i] * (self.sun_side as f32) < 0.0 {
                        0.5
                    } else {
                        -0.4
                    }
                } else if depth > 0.34 * self.height {
                    0.0
                } else if facing < -0.2 {
                    (-facing * 1.4).min(1.0)
                } else if facing > 0.3 {
                    -facing.min(1.0)
                } else {
                    0.0
                };
            }
        }
        if l.haze != 0.0 {
            let left = 1.0 - depth / (l.haze * self.height * l.fs);
            if left <= 0.0 {
                return -1.0;
            }
            d *= left.max(0.12);
        }
        if s.hue.is_some() && h2(p.ox, ((py / f64::from(l.cell)).floor() as i32).wrapping_add(s.seed)) < if s.hue_share != 0.0 { s.hue_share } else { 0.4 } {
            inked(s.hue, false, dark, p); // some of its type is set in the place's own ink
        }
        d.min(0.97)
    }

    fn sample_skyline(&self, world: &World, l: &Layer, i: usize, py: f64, p: &mut Probe) -> f64 {
        let dark = world.theme.dark;
        let s = l.spec;
        let top = f64::from(l.ridge[i]);
        if py < top {
            return -1.0;
        }
        let ii = i as i32;
        let wi = ii.wrapping_add(l.off_i);
        let wc = wi >> 1;
        let storey = ((py - top) / f64::from(l.cell)).floor() as i32;
        p.pool = s.pool;
        p.ox = wi;
        let flicker = if h2(wc, storey) < 0.14 { world.epoch >> 3 } else { 0 };
        let pane = (wc & 1) != 0 && (storey & 1) != 0 && h2(wc, storey.wrapping_add(s.seed.wrapping_mul(7)).wrapping_add(flicker)) > 0.3; // a few windows go on and off
        if s.tone >= 0.95 {
            // a dark front, a character in each lit window, now and then a sign down its side
            let b = floor_div(wi, s.bw);
            let o = wi.wrapping_sub(b.wrapping_mul(s.bw));
            if py - top < l.sub || f64::from(l.ridge[i.saturating_sub(1)]) > py || f64::from(l.ridge[(i + 1).min(l.n - 1)]) > py || o == 0 {
                p.rim = true;
                return 1.0;
            }
            let words = s.signs.unwrap_or(scenes::SIGNS);
            let word = words[modi(b, words.len() as i32) as usize];
            let letters = word.chars().count() as i32;
            if h2(b, s.seed + 21) > 0.5 && wc == (f64::from(b.wrapping_mul(s.bw)) / 2.0).ceil() as i32 + 2 && storey >= 1 && storey <= letters {
                p.lit = true;
                p.sign = word.chars().nth((storey - 1) as usize);
                if let Some(inks) = self.preset.tint_of("signs") {
                    inked(Some(inks[modi(b, inks.len() as i32) as usize]), false, dark, p);
                }
                return 0.6;
            }
            if pane && (ii & 1) == 0 && ((((py - top) / l.sub).floor() as i32) & 1) == 0 {
                // a window: a small square, lit at night, a hole by day
                if dark {
                    p.lit = true;
                    if h2(wc, storey.wrapping_add(5)) < 0.6 {
                        self.tint(dark, "window", p);
                    }
                    return 1.0;
                }
                return 0.01;
            }
            return 1.0;
        }
        if pane {
            0.03
        } else {
            s.tone
        }
    }

    /// Bamboo: thin stems with a gap at each node, a few leaves beside them.
    fn sample_stems(&self, world: &World, l: &Layer, i: usize, py: f64, p: &mut Probe) -> f64 {
        let dark = world.theme.dark;
        let s = l.spec;
        let wi = (i as i32).wrapping_add(l.off_i);
        let b = floor_div(wi, s.stride);
        if h2(b, s.seed + 1) < 0.22 {
            return -1.0;
        }
        let o = wi.wrapping_sub(b.wrapping_mul(s.stride));
        let at = 1 + (h2(b, s.seed) * f64::from(s.stride - 3)) as i32;
        p.pool = s.pool;
        p.ox = wi;
        if o >= at && o < at + s.w {
            if o == at {
                p.rim = true;
            }
            inked(s.hue, true, dark, p);
            return if modf(py + h2(b, s.seed + 2) * 40.0, 5.0 * f64::from(l.cell)) < l.sub { 0.1 } else { s.tone };
        }
        if (o - at).abs() <= 3 && py < self.height * 0.62 && h2(wi, ((py / f64::from(l.cell)) as i32).wrapping_add(s.seed)) > 0.86 {
            p.pool = "blade";
            p.prio = 1;
            inked(s.hue, false, dark, p);
            return 0.3 + 0.3 * s.tone;
        }
        -1.0
    }

    fn in_disc(&self, px: f64, py: f64) -> bool {
        let (Some(dx0), Some(d)) = (self.disc_x, self.disc_spec()) else { return false };
        let r = d.r * self.height * self.disc_scale;
        let dx = px - dx0;
        let dy = py - self.disc_y;
        dx * dx + dy * dy <= r * r && !(d.crescent && (dx - r * 0.5) * (dx - r * 0.5) + (dy + r * 0.15) * (dy + r * 0.15) < r * r * 0.85)
    }

    fn sky_sample(&self, world: &World, l: &Layer, i: usize, py: f64, p: &mut Probe) -> f64 {
        let theme = &world.theme;
        let sky = &self.preset.sky;
        let px = i as f64 * l.sub + l.sub / 2.0;
        p.pool = "dust";
        if let Some(disc) = self.disc_spec() {
            if !self.disc_late && self.in_disc(px, py) {
                p.lit = true;
                p.acc = disc.sun && !theme.dark;
                inked(disc.hue, false, theme.dark, p);
                return 1.0;
            }
        }
        let wi = (i as i32).wrapping_add(l.off_i);
        p.ox = wi;
        if sky.clouds != 0.0 && py < self.fy(sky.floor) {
            let k = n2(f64::from(wi) * 0.03, py * 0.1, 99) * 0.7 + n2(f64::from(wi) * 0.1, py * 0.28, 5) * 0.3;
            let edge = 1.0 - 0.42 * sky.clouds;
            if k > edge {
                p.pool = "cloud";
                return ((k - edge) * 2.2 + 0.08).min(0.42);
            }
        }
        let night = theme.night();
        // at night every place has stars
        let stars = if night {
            night::of(self.preset.name).stars.unwrap_or(if sky.stars != 0.0 { sky.stars } else { 0.8 })
        } else {
            sky.stars
        };
        if stars != 0.0 && h2(wi >> 1, ((py / f64::from(l.cell)).floor() as i32).wrapping_add(300)) > 1.0 - 0.03 * stars {
            p.lit = true;
            p.pool = "star";
            // a few twinkle, each in its own time
            if night
                && theme.lv() >= 2
                && !theme.still
                && h2(wi, (py as i32).wrapping_add(7)) < 0.14
                && ((world.epoch.wrapping_add((h2(wi, 9) * 8.0) as i32) >> 2) & 1) != 0
            {
                return 0.58;
            }
            let drift = if theme.lv() == 3 && !theme.still && !night { (world.epoch >> 2).wrapping_mul(13) } else { 0 };
            return 0.2 + 0.3 * h2(wi.wrapping_add(drift), py as i32);
        }
        0.0
    }

    // ---- the ground in front of the land --------------------------------------------------------

    /// The ground at `ux` (the band's own world, in points), pattern row `row`, `g`
    /// (0 at the horizon, 1 at the bottom) and picture x `px`.
    /// With depth, `fine` is the pixel being asked about on the ground: its column and row in the picture's pixels.
    #[allow(clippy::too_many_arguments)]
    fn ground(&self, world: &World, spec: &GroundSpec, ux: f64, row: i32, g: f64, px: f64, fine: Option<(i32, i32)>, p: &mut Probe) -> f64 {
        let theme = &world.theme;
        let dark = theme.dark;
        let rowf = f64::from(row);
        match spec.kind {
            GroundKind::Plain => {
                if !self.calm {
                    // a river: it winds down from the horizon and widens as it nears, the one clear path through the field
                    let bend = (world.pos / 6.0).floor() * 0.05;
                    let mid = self.width * (0.46 + 0.16 * (g * 2.6 + bend).sin() * (0.35 + g));
                    let half = 8.0 + 58.0 * g * g + 14.0 * g;
                    let off = (px - mid).abs();
                    if off < half {
                        p.pool = "wave";
                        if spec.lava {
                            p.acc = true;
                            p.lit = true;
                            return if off > half - 4.5 { 1.0 } else { 0.55 + 0.4 * (rowf * 2.1 + px * 0.05).sin() };
                        }
                        if off > half - 4.5 {
                            p.rim = true;
                            return 1.0;
                        }
                        self.tint(dark, "river", p);
                        return if (rowf * 2.1 + px * 0.05).sin() > 0.8 { 0.26 } else { 0.01 };
                    }
                }
                p.pool = if g < 0.28 { "flat" } else { spec.pool }; // far off, the ground is only dashes
                if !self.calm {
                    // long dark slabs, and the dark mass in front, ragged on top
                    if n2(ux * 0.011, rowf * 0.9, 31) > 0.66 {
                        p.rim = n2(ux * 0.011, (rowf - 1.0) * 0.9, 31) <= 0.66;
                        return 1.0;
                    }
                    let edge = spec.mass + 0.16 * (n1(ux * 0.07, 71) - 0.5);
                    if g > edge || (g > edge - 0.12 && h2(round(ux / 4.0), 5) > 0.55) {
                        return 1.0;
                    }
                }
                let furrow = if (rowf * 1.25 + n2(ux * 0.006, rowf * 0.3, 23) * 2.4).sin() > 0.15 { 1.0 } else { 0.22 };
                furrow * (if self.calm { 0.13 + 0.3 * g } else { 0.18 + 0.5 * g }) * (0.55 + 0.45 * n2(ux * 0.05, rowf * 1.3, 17))
            }
            GroundKind::Sea => {
                p.pool = "wave";
                if row == 0 {
                    p.rim = true; // the horizon is one ruled line
                    return 1.0;
                }
                if g < 0.07 {
                    // far out, a small sail that keeps its place as the shore goes by
                    let sx = self.width * 0.84 - px;
                    let sy = g / 0.07;
                    if sx > -7.0 && sx < 7.0 && sy < 0.9 && sx.abs() < 7.0 * sy + 0.5 {
                        p.rim = true;
                        p.lit = true;
                        return 1.0;
                    }
                }
                if spec.reflect != 0 {
                    // the mountain, upside down in the lake
                    if let Some(lay) = usize::try_from(spec.reflect - 1).ok().filter(|&k| k < self.n_back).map(|k| &self.layers[k]) {
                        let hgt = self.ground_y - f64::from(lay.ridge[lay.at_x(px)]);
                        if theme.deep {
                            // it is clear at the shore and breaks up the farther it runs
                            let far = g * (self.height - self.ground_y) / (hgt * 0.9).max(1.0);
                            if hgt > 8.0 && far < 1.0 && h2(round(ux / 4.0), row) > 0.1 + 0.5 * far {
                                p.pool = "flat";
                                inked(Some("blue"), false, dark, p);
                                return 0.75 - 0.4 * far;
                            }
                        } else if hgt > 8.0 && g * (self.height - self.ground_y) < hgt * 0.62 && h2(round(ux / 4.0), row) > 0.22 {
                            p.pool = "flat";
                            inked(Some("blue"), false, dark, p);
                            return 0.36;
                        }
                    }
                }
                if let Some(dx) = self.disc_x {
                    // the sun on the water, or the moon (with depth: sparks one pixel high, one or two long)
                    if (px - dx).abs() < 8.0 + 70.0 * g {
                        let spark = match fine {
                            Some((fc, fr)) => h2(floor_div(fc, 1 + (h2(fr, 5) * 2.0) as i32), fr.wrapping_mul(3)) > 0.54 + 0.26 * g,
                            None => h2(round(ux / 3.0), row.wrapping_mul(3)) > 0.52 + 0.3 * g,
                        };
                        if spark {
                            p.lit = true;
                            p.acc = !dark;
                            return 1.0;
                        }
                    }
                }
                let drift = if theme.lv() >= 2 && !theme.still { f64::from(world.epoch) * if theme.lv() == 3 { 0.6 } else { 0.3 } } else { 0.0 };
                let wave = (rowf * 1.9 + n2(ux * 0.014, rowf * 0.6, 3) * 6.0 + drift).sin();
                if wave > 0.45 {
                    if h2(round(ux / 6.0), row) < 0.5 {
                        self.tint(dark, "water", p);
                    }
                    return 0.3 + 0.36 * g;
                }
                0.03 + 0.1 * g
            }
            GroundKind::Street => {
                // the road: a kerb, a broken line down the middle, a little grit
                p.pool = "flat";
                if row == 0 {
                    p.rim = true;
                    return 1.0;
                }
                if (g - 0.565).abs() < 0.03 && ((ux / 36.0).floor() as i32 & 1) != 0 {
                    p.rim = true;
                    return 1.0;
                }
                let along = modf(ux, 900.0); // a zebra crossing every so often
                if along < 110.0 && g > 0.2 && g < 0.72 && ((g * 22.0).floor() as i32 & 1) != 0 {
                    p.lit = true;
                    return 0.56;
                }
                if g < 0.36 && h2(round(ux / 7.0), row.wrapping_mul(3)) > 0.9 {
                    p.lit = true; // lights on the wet road
                    p.pool = "star";
                    return 0.5;
                }
                if h2(round(ux / 5.0), row) > 0.9 {
                    0.4
                } else {
                    0.05 + 0.1 * g
                }
            }
            GroundKind::Regolith => {
                // the Moon's own ground: fine dust, and craters seen from the side
                p.pool = "dust";
                if (row == 2 || row == 5) && px < self.width * 0.5 {
                    // paw prints behind the cats, left and right
                    let n = round(ux / 26.0);
                    if (ux - f64::from(n.wrapping_mul(26))).abs() < 4.0 && (n & 1) == i32::from(row == 5) {
                        p.rim = true;
                        return 1.0;
                    }
                }
                let k = round(ux / 110.0);
                let u = (ux - f64::from(k.wrapping_mul(110))) / (16.0 + 26.0 * h2(k, 5));
                let v = (g - (0.18 + 0.64 * h2(k, 6))) / (0.045 + 0.06 * h2(k, 7));
                let d = u * u + v * v;
                if h2(k, 8) > 0.3 && d < 1.3 {
                    if d > 0.78 {
                        p.rim = v < 0.2;
                        return if v < 0.2 { 1.0 } else { 0.34 };
                    }
                    return 0.02;
                }
                if h2(round(ux / 5.0), row.wrapping_mul(3)) > 0.87 {
                    0.32
                } else {
                    0.04 + 0.07 * g
                }
            }
            GroundKind::Sand => {
                // ripples the wind left, and grains
                p.pool = if g < 0.3 { "dust" } else { "flat" };
                if (rowf * 2.6 + n2(ux * 0.008, rowf * 0.35, 9) * 7.0).sin() > 0.74 {
                    return 0.16 + 0.2 * g;
                }
                if h2(round(ux / 4.0), row.wrapping_mul(5)) > 0.9 {
                    0.3
                } else {
                    0.02
                }
            }
            GroundKind::Floor => {
                // under the bamboo: fallen leaves, patches of shade
                p.pool = "blade";
                if spec.red && h2(round(ux / 5.0), row.wrapping_add(3)) > 0.8 {
                    // what has fallen is the colour of the trees
                    p.acc = true;
                    p.lit = true;
                    let which = ((h2(round(ux / 5.0), row.wrapping_add(9)) * 3.0).floor() as usize).min(2);
                    p.hue = hue(Some(["", "orange", "gold"][which]), dark);
                    return 0.7;
                }
                if n2(ux * 0.01, rowf * 0.8, 31) > 0.72 {
                    return 0.3 + 0.16 * g;
                }
                if h2(round(ux / 6.0), row.wrapping_add(7)) > 0.9 {
                    0.26
                } else {
                    0.02
                }
            }
            GroundKind::Snow => {
                // a field of drifts: wind-lines, a soft shadow here and there
                p.pool = if g < 0.3 { "flat" } else { "wave" };
                if n2(ux * 0.009, rowf * 0.7, 31) > 0.68 {
                    return 0.5 + 0.2 * g;
                }
                if (rowf * 2.3 + n2(ux * 0.02, rowf * 0.5, 9) * 5.0).sin() > 0.55 {
                    0.22 + 0.2 * g
                } else {
                    0.04
                }
            }
        }
    }

    /// The ground in bands that grow from small type at the horizon to large type at the feet; the nearer a band, the faster it runs.
    fn draw_ground(&self, ctx: &Ctx, sink: &mut dyn Sink, p: &mut Probe) {
        if ctx.world.theme.deep {
            self.draw_ground_fine(ctx, sink, p);
            return;
        }
        let Some(spec) = self.ground_spec else { return };
        let world = ctx.world;
        let span = self.height - self.ground_y;
        let mut y = self.ground_y;
        let mut row = 0i32;
        let level = world.theme.lv();
        let least = [8, 6, 4, 4][level];
        let most = [12, 10, 8, 8][level];
        let mut v = [0.0f64; 4];
        while y < self.height + self.tail {
            let g0 = ((y - self.ground_y) / span).min(1.0);
            let cell = (round((f64::from(least) + f64::from(most - least + 1) * g0.powf(1.15)) / 2.0).wrapping_mul(2)).clamp(least, most);
            let sub = f64::from(cell) / 2.0;
            let off = round(world.run() * (0.5 + 2.2 * g0) * 8.0 / f64::from(cell));
            let wide = 2.0 - 1.3 * g0;
            let (col_from, col_to) = self.window_cols(f64::from(cell));
            let cols = ((self.width / f64::from(cell)).ceil() as i32).min(col_to);
            for col in col_from..cols {
                let mut accent = Accent::None;
                for (k, slot) in v.iter_mut().enumerate() {
                    let k = k as i32;
                    let px = f64::from(col * 2 + (k & 1)) * sub + sub / 2.0;
                    let py = y + f64::from(k >> 1) * sub + sub / 2.0;
                    p.reset();
                    let ux = (px - self.width / 2.0 + f64::from(off.wrapping_mul(cell))) * wide;
                    let d = self.ground(world, &spec, ux, row * 2 + (k >> 1), ((py - self.ground_y) / span).min(1.0), px, None, p);
                    *slot = self.finish(world, p, d, px, py);
                    if p.acc {
                        accent = if p.hue != 0 { Accent::Hue(p.hue) } else { Accent::Vermilion };
                    }
                }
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
                self.paint_cell(ctx, sink, &v, &PAINT, &job);
            }
            y += f64::from(cell);
            row += 1;
        }
        sink.layer_end();
    }

    // ---- the seam: where the keyboard meets whatever is above it ----------------------------------

    /// Whether the place itself covers the point (so the thinning leaves it): a layer answers "here", or it is inside the disc.
    #[must_use]
    pub fn kept(&self, world: &World, px: f64, py: f64) -> bool {
        if self.in_disc(px, py) {
            return true;
        }
        let reach = self.lift + self.inset;
        let mut p = Probe::default();
        for l in &self.layers {
            if l.spec.kind != LayerKind::Stems && py < l.min_y {
                continue; // (this layer does not reach so high: nothing to ask of it)
            }
            let i = l.at_x(px);
            // each stem of bamboo ends at its own height above the edge
            if l.spec.kind == LayerKind::Stems
                && py < self.inset
                && py - self.inset < -reach * (0.15 + 0.85 * h2(floor_div((i as i32).wrapping_add(l.off_i), l.spec.stride), l.spec.seed + 77))
            {
                continue;
            }
            p.reset();
            if self.sample(world, l, i, py, &mut p) >= 0.0 {
                return true;
            }
        }
        false
    }

    /// The blocks the seam takes away, and the stars that have got out above the edge. With a strip
    /// above the keys (`lift`) the paper thins up into the strip; with `inset` (no height added) it
    /// thins inside the keyboard's own top. Uses the frame as last prepared.
    pub fn draw_seam(&self, world: &World, sink: &mut dyn Sink, colors: Colors) {
        let Some(z) = self.seam_spec else { return };
        if (self.lift <= 0.0 && self.inset <= 0.0) || world.theme.opaque {
            return;
        }
        let u = if world.theme.deep { 1.0 } else { seam::BLOCK }; // with depth, the edge in the finest grain
        let cols = (self.width / u).ceil() as i32;
        let reach = self.lift + self.inset;
        // in the fog between two places, and while arriving, the edge loosens further
        let band = z.band * (1.0 + 0.6 * (1.0 - world.fog) + 0.9 * (1.0 - self.formed));
        let drift = f64::from(self.sky.off_i) * self.sky.sub;
        let inner = z.inner * if self.lift > 0.0 { 1.0 } else { 0.5 };
        let first = -((self.lift / u) as i32);
        for bx in 0..cols {
            let px = f64::from(bx) * u + u / 2.0;
            let bot = inner + if z.wander != 0.0 { (fbm1((px + drift) * 0.03, 77) - 0.5) * 2.0 * z.wander } else { 0.0 };
            let top = (-reach).max(bot - band);
            let mut by = first;
            while f64::from(by) * u < self.inset + bot {
                let py = f64::from(by) * u + u / 2.0;
                if (py - self.inset - top) / (bot - top) < seam::grain(z.grain, bx, by) && !self.kept(world, px, py) {
                    sink.erase(px - u / 2.0, py - u / 2.0, u, u);
                }
                by += 1;
            }
        }
        if z.leak != 0.0 {
            // a few stars have got out
            let off = (drift / u).floor() as i32;
            for bx in 0..cols {
                for by in first..(self.inset / u) as i32 {
                    if h2(bx.wrapping_add(off), by + 700) < 0.016 * z.leak * (1.0 + ((f64::from(by) + 0.5) * u - self.inset) / reach) {
                        sink.rect(f64::from(bx) * u, f64::from(by) * u, u, u, colors.ink);
                    }
                }
            }
        }
    }

    // ---- the sun or the moon, and what moves in the air -------------------------------------------

    fn draw_disc(&self, ctx: &Ctx, sink: &mut dyn Sink) {
        let (Some(dx0), Some(d)) = (self.disc_x, self.disc_spec()) else { return };
        let world = ctx.world;
        let theme = &world.theme;
        let r = d.r * self.height * self.disc_scale;
        let u = if theme.deep { 1.0 } else { 3.0 }; // with depth, a rounder sun
        let own = hue(d.hue, theme.dark);
        let color = Colors::with_alpha(
            if own != 0 {
                own
            } else if d.sun && !theme.dark {
                ctx.c.red
            } else {
                ctx.c.ink
            },
            world.fog,
        );
        let formed = self.formed;
        // (with depth, nothing further than DISC_MARGIN outside the picture is drawn: a keyboard's sun and its air are drawn
        // whole, instruction for instruction as Android draws them, while a disc on a picture of thousands of points does not
        // cost the square of its size in points nobody sees; the first-version picture keeps the prototype's list exactly)
        let (left, right, top, bottom) = if theme.deep {
            (-DISC_MARGIN, self.width + DISC_MARGIN, -self.lift - DISC_MARGIN, self.height + self.tail + DISC_MARGIN)
        } else {
            (f64::MIN, f64::MAX, f64::MIN, f64::MAX)
        };
        let from = |start: f64, edge: f64, step: f64| if start < edge - step { start + ((edge - step - start) / step).floor() * step } else { start };
        if theme.deep && !d.earth && formed >= 1.0 {
            // its own air: a ring of its colour thinning away from it
            let far = r * 1.7 + 6.0;
            let x_end = (dx0 + far).min(right);
            let y_end = (self.disc_y + far).min(bottom);
            let mut yy = from((self.disc_y - far).floor(), top, 1.0) as i32;
            while f64::from(yy) < y_end {
                let mut xx = from((dx0 - far).floor(), left, 1.0) as i32;
                while f64::from(xx) < x_end {
                    let dd = ((f64::from(xx) + 0.5 - dx0).hypot(f64::from(yy) + 0.5 - self.disc_y) - r) / (far - r);
                    if dd > 0.04 && dd < 1.0 && bayer(xx, yy) < 0.42 * (1.0 - dd) * (1.0 - dd) {
                        sink.rect(f64::from(xx), f64::from(yy), 1.0, 1.0, color);
                    }
                    xx += 1;
                }
                yy += 1;
            }
        }
        let mut y = from(((self.disc_y - r) / u).floor() * u, top, u);
        while y < (self.disc_y + r).min(bottom) {
            let mut x = from(((dx0 - r) / u).floor() * u, left, u);
            while x < (dx0 + r).min(right) {
                let dx = x + u / 2.0 - dx0;
                let dy = y + u / 2.0 - self.disc_y;
                if (formed >= 1.0 || h2(x as i32, (y as i32).wrapping_add(5)) < (formed - 0.25) / 0.6)
                    && dx * dx + dy * dy <= r * r
                    && !(d.crescent && (dx - r * 0.5) * (dx - r * 0.5) + (dy + r * 0.15) * (dy + r * 0.15) < r * r * 0.85)
                {
                    let c = if d.earth { earth::color(dx / r, dy / r, if theme.still { 0 } else { world.epoch }) } else { color };
                    sink.rect(x, y, u, u, c);
                }
                x += u;
            }
            y += u;
        }
    }

    /// Nothing here is stored: where each bird, flake or leaf is follows from the turn of the type
    /// (`world.epoch`), so they move when the type does and stop when it stops.
    fn draw_air(&self, ctx: &Ctx, sink: &mut dyn Sink) {
        let world = ctx.world;
        let theme = &world.theme;
        let c = ctx.c;
        let sky = &self.preset.sky;
        let t = world.epoch;
        let tf = f64::from(t);
        if theme.night() && !theme.still && theme.lv() >= 1 {
            let n = night::of(self.preset.name).fireflies;
            if n > 0 {
                self.fireflies(world, sink, c, n);
            }
        }
        let many = [0, 0, 1, 2][theme.lv()];
        if theme.still {
            return;
        }
        let w = self.width;
        if many > 0 {
            if theme.dark {
                // at night, now and then, a falling star
                let k = floor_div(t, 34);
                let a = f64::from(t.wrapping_sub(k.wrapping_mul(34)));
                if a < 5.0 && h2(k, 88) < 0.6 {
                    let x0 = h2(k, 89) * w * 0.7;
                    let y0 = if self.calm { 3.0 + h2(k, 90) * 10.0 } else { self.height * (0.05 + 0.15 * h2(k, 90)) };
                    for i in 0..7 {
                        let fi = f64::from(i);
                        sink.rect(q(x0 + a * 16.0 - fi * 4.0, 2.0), q(y0 + a * 4.0 - fi, 2.0), if i != 0 { 3.0 } else { 4.0 }, 2.0, c.ink);
                    }
                }
            }
            if sky.birds != 0 {
                for k in 0..sky.birds * many {
                    let kf = f64::from(k);
                    let x = ((h2(k, 61) * (w + 60.0) + tf * (2.2 + h2(k, 62) * 1.6)) % (w + 60.0)) - 30.0;
                    let y = self.fy(0.08 + 0.2 * h2(k, 63)) + (tf * 0.3 + kf).sin() * 4.0;
                    let ch = if (t.wrapping_add(k) >> 1) & 1 != 0 { 'へ' } else { 'ー' };
                    sink.text(ch, q(x, 2.0), q(y, 2.0), 10, false, c.ink, REGULAR);
                }
            }
            if let Some(fall) = sky.fall {
                let top = self.height * 0.86;
                let plain = {
                    let h = if fall.hues.is_none() { hue(fall.hue, theme.dark) } else { 0 };
                    if h != 0 {
                        h
                    } else if fall.red {
                        c.red
                    } else {
                        c.ink
                    }
                };
                let glyphs: Vec<char> = fall.glyphs.chars().collect();
                if !glyphs.is_empty() {
                    for k in 0..22 * many {
                        let speed = 0.6 + 0.8 * h2(k, 71);
                        let x = modf(modf(h2(k, 72) * w + tf * fall.dx * speed * 3.0, w) + w, w);
                        let y = modf(modf(h2(k, 73) * top + tf * fall.dy * speed * 3.0, top) + top, top) - self.lift; // it falls in from above the edge
                        let ink = match fall.hues {
                            Some(inks) if !inks.is_empty() => {
                                let h = hue(Some(inks[k as usize % inks.len()]), theme.dark);
                                if h != 0 {
                                    h
                                } else {
                                    c.red
                                }
                            }
                            _ => plain,
                        };
                        sink.text(glyphs[k as usize % glyphs.len()], q(x, 2.0), q(y, 2.0), 8, false, ink, REGULAR);
                    }
                }
            }
            if sky.plume {
                // what the mountain breathes out: it glows as it leaves, then it is smoke, and the wind has it
                if let Some(fire) = self.layers[..self.n_back].iter().find(|l| l.spec.lava) {
                    let ax = fire.spec.at * w;
                    let ay = fire.base_y - fire.amp * self.height * fire.fs * 0.9;
                    let smoke = ['・', '。', '◦', '○', '◯', '〇', '〇', '●'];
                    for k in 0..30 * many {
                        let kf = f64::from(k);
                        let age = modf(tf * 0.9 + kf * 2.3, 32.0);
                        let x = ax + (kf * 1.9 + age * 0.22).sin() * (2.0 + age * 0.8) + age * age * 0.06;
                        let y = ay - 4.0 - age * 3.6;
                        let gold = hue(Some("gold"), theme.dark);
                        let ink = if age < 2.0 {
                            if gold != 0 {
                                gold
                            } else {
                                c.red
                            }
                        } else if age < 4.5 {
                            c.red
                        } else {
                            c.ink
                        };
                        let size = if age < 6.0 {
                            9
                        } else if age < 16.0 {
                            13
                        } else {
                            17
                        };
                        let at = ((age / 4.0).floor() as i32).clamp(0, 7) as usize;
                        sink.text(smoke[at], q(x, 2.0), q(y, 2.0), size, false, Colors::with_alpha(ink, (1.0 - age / 34.0).max(0.2)), REGULAR);
                    }
                    for k in 0..5 * many {
                        // what it throws: up, out, and down again
                        let span = 12 + (k % 3) * 3;
                        let age = t.wrapping_add(k * 4) % (span + 6);
                        if age > span {
                            continue;
                        }
                        let u = f64::from(age) / f64::from(span);
                        let x = ax + (h2(k, 91) - 0.5) * 150.0 * u;
                        let y = ay - 46.0 * (std::f64::consts::PI * (u * 0.9 + 0.05).min(1.0)).sin() * (0.7 + 0.6 * h2(k, 92)) + 30.0 * u * u;
                        let ink = {
                            let h = hue(Some(if u < 0.5 { "gold" } else { "orange" }), theme.dark);
                            if h != 0 {
                                h
                            } else {
                                c.red
                            }
                        };
                        sink.rect(q(x, 2.0), q(y, 2.0), 3.0, 3.0, ink);
                    }
                }
            }
            if sky.tumble {
                // tumbleweed, bowling along the ridge
                let ochre = {
                    let h = hue(Some("ochre"), theme.dark);
                    if h != 0 {
                        h
                    } else {
                        c.ink
                    }
                };
                for k in 0..many {
                    let span = w + 40.0;
                    let x = modf(modf(h2(k, 81) * w - f64::from(t.wrapping_mul(3 + k)), span) + w + 40.0, span) - 20.0;
                    let y = self.ridge_at(x.min(w - 1.0).max(0.0)) - 5.0 - (tf * 0.9 + f64::from(k)).sin().abs() * 5.0;
                    sink.text(if t & 1 != 0 { '◯' } else { '〇' }, q(x, 2.0), q(y, 2.0), 11, false, ochre, REGULAR);
                }
            }
        }
        self.spectacle(ctx, sink);
        sink.layer_end();
    }

    /// The storm of type, the firework or the flock, and the birds on the candidates: all in the world's own type, in its own grain.
    fn spectacle(&self, ctx: &Ctx, sink: &mut dyn Sink) {
        let world = ctx.world;
        let m = world.moment();
        if !m.on {
            return;
        }
        let sp = &world.spectacle;
        let c = ctx.c;
        let pool = self.preset.back.iter().chain(self.preset.front).next().map_or("dust", |l| l.pool);
        let ground = self.ridge_at(self.width / 2.0);
        // Typing fast: the wind's lines race across the sky above the ridge, under the storm.
        sp.wind(m, self.width, (ground - 6.0).max(30.0), |ch, x, y| sink.text(ch, x, y, 10, false, c.ink, REGULAR));
        let turn = world.epoch / 4 + 9;
        for f in sp.storm(m, self.width, (ground + 30.0).max(60.0), |k| ctx.pools.glyph(pool, 0.5, h2(k, turn))) {
            sink.text(f.ch, q(f.x, 2.0), q(f.y, 2.0), f.size, false, if f.red { c.red } else { c.ink }, REGULAR);
        }
        for f in sp.burst(m, world.theme.dark, self.width, ground, '｜', &['＊', '゜', '・', '゛', '☆']) {
            sink.text(f.ch, q(f.x, 2.0), q(f.y, 2.0), f.size, false, if f.red { c.red } else { c.ink }, REGULAR);
        }
        // Pixel birds, each with a margin of paper: all the paper first, so one bird's margin never cuts into another.
        let rare = self.preset.rare > 0.0; // the candidates' birds keep to the common places (iOS)
        for cell in [BirdCell::Paper, BirdCell::Ink] {
            let color = if cell == BirdCell::Ink { c.ink } else { c.paper };
            let mut put = |b: BirdDraw| b.cells(|x, y, u, what| if what == cell { sink.rect(x, y, u, u, color) });
            if !world.theme.dark {
                sp.flock(m, self.width, ground, &mut put);
            }
            if !rare {
                sp.birds(m, &mut put);
            }
        }
    }

    // ---- cells ----------------------------------------------------------------------------------

    /// Ripples, the arrival, the fog, the bottom edge and the keyboard's own type, applied to whatever a layer answered.
    fn finish(&self, world: &World, p: &mut Probe, density: f64, px: f64, py: f64) -> f64 {
        let mut d = density;
        for r in &world.ripples {
            // a key press runs out through the land as a ring
            let dist = (px - r.x).hypot((py - r.y) * 1.4);
            let ring = f64::from(world.tick.wrapping_sub(r.t).wrapping_mul(15));
            if (dist - ring).abs() < 6.0 {
                d = if d > 0.5 { 0.06 } else { 0.9 };
                p.lit = true;
            }
        }
        if world.theme.dark && d > 0.95 && !p.lit {
            d = if p.rim { 1.0 } else { 0.0 }; // at night solid ground is darkness, but its outline stays, and so do lights
        }
        let formed = self.formed;
        if formed < 1.0 && formed * 1.4 < px / self.width * 0.4 + h2((px as i32) >> 3, ((py as i32) >> 3).wrapping_add(17)) * 0.5 {
            return 0.0; // arriving: not set yet
        }
        d *= world.fog; // near a border the land dissolves into its own type, then into nothing
        let fade = self.fade.filter(|f| f.is_finite() && *f >= 0.0).unwrap_or(FADE);
        if fade > 0.0 && matches!(self.framing, Framing::Rows | Framing::Skyline) && self.tail <= 0.0 && py > self.height - fade {
            d *= ((self.height - py) / fade).clamp(0.0, 1.0).powf(1.15); // and at the keyboard's bottom edge
        }
        match &self.quiet {
            Some(m) if !p.lit && !p.hard => {
                // and it thins round the keyboard's own type
                let qy = ((py as i32) >> 1).clamp(0, self.qh as i32 - 1) as usize;
                let qx = ((px as i32) >> 1).clamp(0, self.qw as i32 - 1) as usize;
                d * f64::from(m[qy * self.qw + qx])
            }
            _ => d,
        }
    }

    /// What a layer need not draw: for each column of cells, the first row wholly below the top of
    /// land drawn after it. `ground_first`: `Some(false)` when the ground is drawn after the land (it
    /// covers too); `None` for the sky, for which only the layers count.
    fn hidden_below(&self, l: &Layer, later: &[&Layer], ground_first: Option<bool>) -> Vec<i32> {
        let cell = f64::from(l.cell);
        let m = l.m.max(1) as usize;
        let cols = l.n / m;
        let covers: Vec<&&Layer> = later.iter().filter(|o| o.haze == 0.0 && o.spec.kind != LayerKind::Stems && !std::ptr::eq(**o, l)).collect();
        let ground_cut = if ground_first == Some(false) && self.ground_spec.is_some() { self.ground_y } else { f64::MAX };
        let rows_all = ((self.height + self.tail) / cell).ceil() as i32;
        (0..cols)
            .map(|col| {
                let mut lowest = 0.0f64;
                for k in 0..m {
                    let x = (col * m + k) as f64 * l.sub + l.sub / 2.0;
                    let mut top = ground_cut;
                    for o in &covers {
                        top = top.min(f64::from(o.ridge[o.at_x(x)]));
                    }
                    if top > lowest {
                        lowest = top;
                    }
                }
                if lowest >= f64::MAX / 2.0 {
                    rows_all
                } else {
                    rows_all.min((lowest / cell).ceil() as i32 + 2)
                }
            })
            .collect()
    }

    fn draw_layer(&self, ctx: &Ctx, sink: &mut dyn Sink, p: &mut Probe, l: &Layer, pass: &LayerPass) {
        let world = ctx.world;
        let cell = l.cell;
        let cellf = f64::from(cell);
        let sub = l.sub;
        let m = l.m.max(1);
        let mm = (m * m) as usize;
        let (row_from, row_to) = pass.rows.unwrap_or((i32::MIN, i32::MAX));
        let rows = (((self.height + self.tail) / cellf).ceil() as i32).min(row_to);
        let fit = (l.n / m as usize) as i32;
        let cols = match pass.col_to {
            Some(to) => to.min(fit),
            None => ((self.width / cellf).ceil() as i32).min(fit),
        };
        let mut paint = PAINT;
        paint.m = m;
        paint.plane = l.air;
        if world.theme.night() {
            let sky_like = l.spec.pool == "dust";
            let near = l.spec.speed >= 0.45;
            let mid = l.spec.speed >= 0.15;
            paint.night_body = if sky_like {
                0.0
            } else if near {
                0.14
            } else if mid {
                0.32
            } else {
                0.5
            };
            paint.night_dim = if sky_like {
                0.0
            } else if near {
                0.15
            } else if mid {
                0.42
            } else {
                0.68
            };
            paint.night_hue = night::AIR;
        }
        // Rows wholly above everything the layer has are skipped: nothing there is the layer's.
        let above = if l.spec.kind == LayerKind::Stems || pass.is_sky { i32::MIN } else { ((l.min_y / cellf).floor() as i32).saturating_sub(1) };
        let first_row = (-((self.lift / cellf).ceil() as i32)).max(row_from).max(above);
        let mut v = vec![0.0f64; mm];
        let wx0 = l.off_i / m;
        let (col_from, col_to) = self.window_cols(cellf);
        let cols = cols.min(col_to);
        for r in first_row..rows {
            for col in col_from..cols {
                if pass.row_limit.is_some_and(|lim| (col as usize) < lim.len() && r >= lim[col as usize]) {
                    continue; // hidden by land that comes after
                }
                let mut pool = l.spec.pool;
                let mut best = -1;
                let mut accent = Accent::None;
                let mut sign = None;
                let mut firm = false;
                let mut bare = false;
                let mut shade = 0.0f64;
                for (k, slot) in v.iter_mut().enumerate() {
                    let k = k as i32;
                    let i = (col * m + k % m) as usize;
                    let py = f64::from(r.wrapping_mul(m).wrapping_add(k / m)) * sub + sub / 2.0;
                    p.reset();
                    let d = if pass.is_sky { self.sky_sample(world, l, i, py, p) } else { self.sample(world, l, i, py, p) };
                    *slot = if d < 0.0 { -1.0 } else { self.finish(world, p, d, i as f64 * sub + sub / 2.0, py) };
                    if d >= 0.0 && p.shade.abs() > shade.abs() {
                        shade = p.shade;
                    }
                    if d >= 0.9 || p.hard || p.rim {
                        firm = true;
                    }
                    if p.bare {
                        bare = true;
                    }
                    if d >= 0.0 && p.prio > best {
                        best = p.prio;
                        pool = p.pool;
                    }
                    if p.acc && (d >= 0.5 || p.hue != 0) && d > 0.02 {
                        accent = if p.hue != 0 { Accent::Hue(p.hue) } else { Accent::Vermilion };
                    }
                    if p.sign.is_some() {
                        sign = p.sign;
                    }
                }
                paint.firm = firm;
                paint.no_type = bare;
                paint.shade = shade;
                let job = CellJob {
                    x: f64::from(col) * cellf,
                    y: f64::from(r) * cellf,
                    cell,
                    part: pool,
                    wx: col.wrapping_add(wx0),
                    row: r,
                    seed: l.spec.seed,
                    cover: pass.cover,
                    accent,
                    sign,
                };
                self.paint_cell(ctx, sink, &v, &paint, &job);
            }
        }
        sink.layer_end();
    }

    /// One cell of a grid: `v` holds its blocks (`m` to a side; -1 where the layer is not). What is
    /// behind is covered, then the cell is either mosaic (outlines and heavy tones) or one glyph. Pale
    /// areas leave cells empty and nudge the glyphs, so the type scatters.
    fn paint_cell(&self, ctx: &Ctx, sink: &mut dyn Sink, v: &[f64], paint: &Paint, job: &CellJob) {
        paint_cell_at(self.formed, ctx, sink, v, paint, job);
    }
}

/// One cell of type painted on its own, outside any place: the prototype's `paintCell({ f: 1 }, …)`, which the app's
/// pages use for their own ranges and charts (`rangeP` of 行旅, the parts of the day, the bands). The cell is `cell`
/// points square at `at`; `v` holds its four blocks (0..1, -1 where there is nothing), `part` names the script or pool,
/// `place` is the cell's column, row and seed in its own grid (which glyph, and the screen), and `ink` an ink of its own
/// (`None`: the plain ink). It is drawn as a cell of the land is with the world's level, appearance and turn of the
/// type, fully formed, covering what is behind its blocks with the paper.
#[allow(clippy::too_many_arguments)]
pub fn paint_loose_cell(world: &World, pools: &Pools, sink: &mut dyn Sink, colors: Colors, at: (f64, f64), cell: i32, v: &[f64; 4], part: &'static str, place: (i32, i32, i32), ink: Option<u32>) {
    let ctx = Ctx { world, pools, c: colors };
    let job = CellJob {
        x: at.0,
        y: at.1,
        cell: cell.max(1),
        part,
        wx: place.0,
        row: place.1,
        seed: place.2,
        cover: true,
        accent: ink.map_or(Accent::None, Accent::Hue),
        sign: None,
    };
    paint_cell_at(1.0, &ctx, sink, v, &PAINT, &job);
}

/// [`Scape::paint_cell`], for a picture formed this far.
fn paint_cell_at(formed: f64, ctx: &Ctx, sink: &mut dyn Sink, v: &[f64], paint: &Paint, job: &CellJob) {
    let world = ctx.world;
    let theme = &world.theme;
    let night = theme.night();
    let c = ctx.c;
    let m = paint.m.max(1);
    let (x, y, cell) = (job.x, job.y, job.cell);
    let cellf = f64::from(cell);
    let mm = (m * m) as usize;
    let sub = cellf / f64::from(m);
    let block = |k: usize| (x + (k as i32 % m) as f64 * sub, y + (k as i32 / m) as f64 * sub);
    let mut mean = 0.0;
    let mut top = 0.0f64;
    let mut any = false;
    let mut whole = true;
    for &d in &v[..mm] {
        if d >= 0.0 {
            any = true;
            mean += d;
            if d > top {
                top = d;
            }
        } else {
            whole = false;
        }
    }
    if !any {
        return;
    }
    let (wx, row, seed) = (job.wx, job.row, job.seed);
    // the screen's threshold of block k: the cell's own place in the world's pixels
    let screen = |k: usize| bayer(wx.wrapping_mul(m).wrapping_add(k as i32 % m), row.wrapping_mul(m).wrapping_add(k as i32 / m));
    // What is behind is covered: one block if the cell is all the layer's, else block by block.
    if job.cover {
        if whole {
            sink.rect(x, y, cellf, cellf, c.paper);
        } else {
            for (k, &d) in v[..mm].iter().enumerate() {
                if d >= 0.0 {
                    let (bx, by) = block(k);
                    sink.rect(bx, by, sub, sub, c.paper);
                }
            }
        }
        if paint.night_body > 0.0 {
            // at night the plane has a body: a screen of the night's air, held to the plane
            for (k, &d) in v[..mm].iter().enumerate() {
                if d >= 0.0 && screen(k) < paint.night_body {
                    let (bx, by) = block(k);
                    sink.rect(bx, by, sub, sub, paint.night_hue);
                }
            }
        }
    }
    if job.cover && paint.shade != 0.0 && (paint.shade > 0.0 || night) {
        // the flank away from the light (at night also the one toward it): two steps of a screen
        let amt = if paint.shade.abs() > 0.6 { 0.5 } else { 0.25 };
        let tone = if paint.shade > 0.0 { Scape::shade_ink(c, theme.dark) } else { night::PALE };
        for (k, &d) in v[..mm].iter().enumerate() {
            if (0.0..0.9).contains(&d) && screen(k) < amt {
                let (bx, by) = block(k);
                sink.rect(bx, by, sub, sub, tone);
            }
        }
    }
    mean /= mm as f64;
    if mean < 0.03 {
        return;
    }
    let mut ink = match job.accent {
        Accent::None => c.ink,
        Accent::Vermilion => c.red,
        Accent::Hue(h) => h,
    };
    if night {
        // moonlit, bluer and dimmer far off
        ink = if job.accent != Accent::None {
            night::accent(ink, paint.night_dim, paint.firm)
        } else {
            night::ink(
                c.ink,
                if paint.bright {
                    0.0
                } else if paint.firm {
                    paint.night_dim * 0.5
                } else {
                    paint.night_dim
                },
            )
        };
    } else if paint.plane != 0.0 {
        ink = night::mix(ink, c.paper, if paint.firm { paint.plane * 0.3 } else { paint.plane }); // far off: paler, its outline less so
    }
    let pool = Pools::script(job.part, wx, row, seed);
    let face_of = if job.sign.is_some() { "kata" } else { pool };
    let size = round(cellf * pools::face_scale(face_of));
    let mono = pools::is_mono(face_of);
    if let Some(sign) = job.sign {
        sink.text(sign, x + cellf / 2.0, y + cellf / 2.0 + 0.5, size, mono, ink, paint.weight);
        return;
    }
    if top >= 0.9 && (formed >= 1.0 || h2(wx, row.wrapping_add(seed).wrapping_add(222)) < (formed - 0.5) / 0.4) {
        // arriving: type first, form after
        for (k, &d) in v[..mm].iter().enumerate() {
            if d >= 0.9 {
                let (bx, by) = block(k);
                sink.rect(bx, by, sub, sub, ink);
            }
        }
        if mean > 0.6 {
            return; // a cell that is mostly solid is only solid
        }
    }
    if paint.no_type {
        return; // what is drawn in pixels (a crown) has no type among it
    }
    let t = (mean / 0.6).min(1.0);
    if h2(wx, row.wrapping_mul(13).wrapping_add(seed).wrapping_add(5)) > [0.12, 0.22, 0.3, 0.44][theme.lv()] + 0.95 * t + paint.dense {
        return;
    }
    let turn = floor_div(world.epoch.wrapping_add((h2(wx, row.wrapping_mul(5).wrapping_add(seed).wrapping_add(11)) * 12.0) as i32), 12)
        .wrapping_add(if formed < 1.0 { 3 + ((formed * f64::from(FORM)).floor() as i32).wrapping_mul(5) } else { 0 });
    let echo = world.echo.filter(|e| pool == "pinyin" && world.tick.wrapping_sub(e.t) < 30 && h2(wx.wrapping_add(e.n.wrapping_mul(31)), row.wrapping_add(seed)) < 0.14);
    let mut ch: Option<char> = if let Some(e) = echo {
        e.ch
    } else {
        let said = ctx.pools.poem(pool).map(|line| line[modi(wx.wrapping_add(row.wrapping_mul(17)).wrapping_add(turn.wrapping_mul(5)), line.len() as i32) as usize]);
        let rank = said.and_then(|s| ctx.pools.rank(pool, s));
        match (said, rank) {
            (Some(s), Some(r)) if (r - t).abs() < 0.4 => Some(s),
            _ => Some(ctx.pools.glyph(pool, t, h2(wx.wrapping_add(turn.wrapping_mul(7919)), row.wrapping_mul(7).wrapping_add(seed).wrapping_add(3)))),
        }
    };
    let mut color = ink;
    if theme.lv() >= 2 && !theme.still {
        // Wind: a slanting band crosses the land now and then, and the type under it leans.
        let excite = world.spectacle.excite();
        if (pools::shares(job.part).is_some() || job.part == "grass")
            && modf(f64::from(wx) * 0.5 + f64::from(row) * 0.9 - f64::from(world.epoch) * (2.0 + 3.0 * excite), 70.0 - 36.0 * excite) < 2.2 + 3.0 * excite
        {
            ch = Some(ctx.pools.glyph("blade", t, h2(wx, row.wrapping_add(3))));
        }
        if world.tick < world.glitch && h2(wx.wrapping_add(world.tick.wrapping_mul(7)), row.wrapping_mul(3).wrapping_add(seed)) < 0.1 {
            let moji = ctx.pools.moji();
            ch = Some(moji[((h2(wx, world.tick.wrapping_add(row)) * moji.len() as f64) as usize).min(moji.len() - 1)]);
            color = c.red;
        }
    }
    let Some(ch) = ch else { return }; // (an echo of a key that typed nothing draws nothing)
    let loose = if pool == "pixel" { 0.0 } else { 1.0 }; // a pixel stays on its grid; only the grace notes are nudged
    sink.text(
        ch,
        x + cellf / 2.0 + loose * (h2(wx, row.wrapping_add(seed).wrapping_add(91)) - 0.5) * cellf * 0.34,
        y + cellf / 2.0 + 0.5 + loose * (h2(wx, row.wrapping_add(seed).wrapping_add(57)) - 0.5) * cellf * 0.3,
        size,
        mono,
        color,
        paint.weight,
    );
}

/// The ink of this name by day or by night, or 0 for none.
fn hue(name: Option<&str>, dark: bool) -> u32 {
    match name {
        Some(n) if !n.is_empty() => scenes::hue(n, dark).unwrap_or(0),
        _ => 0,
    }
}

/// The ink `name` on the block being asked about (lit as well when `lit`).
fn inked(name: Option<&str>, lit: bool, dark: bool, p: &mut Probe) -> u32 {
    let v = hue(name, dark);
    if v != 0 {
        p.acc = true;
        p.hue = v;
        if lit {
            p.lit = true;
        }
    }
    v
}

fn prepare_land(l: &mut Layer, c: &LandCtx) {
    let base = l.base_y;
    let amp = l.amp * c.height * l.fs;
    let u = f64::from(l.cell) / 8.0;
    let s = l.spec;
    let n = l.n;
    let ni = n as i32;
    for i in 0..n {
        let ii = i as i32;
        let wi = ii.wrapping_add(l.off_i);
        let w = f64::from(wi) * l.sub / 4.0;
        let mut value = match s.shape {
            LandShape::Peaks => {
                let t = w * s.freq + f64::from(s.seed) * 0.37;
                let k = t.floor();
                let f = t - k;
                (1.0 - (2.0 * f - 1.0).abs()) * (0.5 + 0.5 * h2(k as i32, s.seed + 5)) * 0.85 + 0.15 * fbm1(w * s.freq * 5.0, s.seed + 2)
            }
            LandShape::Island => (fbm1(w * s.freq, s.seed) - 0.5).max(0.0) * 2.0,
            LandShape::Flat => 0.0,
            LandShape::Hills => fbm1(w * s.freq, s.seed),
            LandShape::Cone => {
                // one mountain, alone and far off: it keeps its place while the land goes by
                let axis = f64::from(ii) * l.sub + l.sub / 2.0 - s.at * c.width;
                let d = axis.abs() / (s.spread * l.amp * c.height * c.own_fs.unwrap_or(if c.rows { 0.62 } else { 0.22 }));
                l.apex[i] = axis as f32;
                let mut v0 = (if s.crater { 0.9f64 } else { 0.95 }).min((1.0 - d).max(0.0).powf(1.75) * 1.06) + 0.012 * n1(f64::from(wi) * 0.5, s.seed);
                if s.crater && d < 0.085 {
                    v0 -= 0.045 * (1.0 - d / 0.085);
                }
                v0
            }
            LandShape::Dunes => {
                // long backs, short faces
                let t = w * s.freq + f64::from(s.seed) * 0.37;
                let k = t.floor();
                let f = t - k;
                let crest = if s.crest != 0.0 { s.crest } else { 0.7 };
                let sx = if f < crest { f / crest } else { (1.0 - f) / (1.0 - crest) };
                l.apex[i] = if f >= crest { 1.0 } else { 0.0 };
                (0.4 + 0.6 * h2(k as i32, s.seed + 5)) * sx * sx * (3.0 - 2.0 * sx) * 0.9 + 0.1 * fbm1(w * s.freq * 3.0, s.seed + 2)
            }
            LandShape::Mesa => {
                // table rock: walls, a flat top, a little scree
                let t = w * s.freq + f64::from(s.seed) * 0.37;
                let k = t.floor();
                let f = t - k;
                let up = if h2(k as i32, s.seed + 5) > 0.42 { 0.45 + 0.55 * h2(k as i32, s.seed + 6) } else { 0.0 };
                let m = (f - 0.2).min(0.8 - f);
                if m >= 0.0 {
                    up * (0.3 + m / 0.03).min(1.0)
                } else {
                    up * 0.3 * (1.0 + m / 0.1).max(0.0)
                }
            }
            LandShape::Craters => {
                // bowls, each with a raised lip
                let t = w * s.freq + f64::from(s.seed) * 0.37;
                let k = t.floor();
                let f = t - k;
                let r = 0.12 + 0.16 * h2(k as i32, s.seed + 6);
                let d = (f - 0.5).abs() / r;
                let mut v0 = 0.5 + 0.25 * fbm1(w * s.freq * 2.3, s.seed);
                if h2(k as i32, s.seed + 5) > 0.3 {
                    if d < 1.0 {
                        v0 -= 0.34 * (1.0 - d * d);
                    } else if d < 1.35 {
                        v0 += 0.12 * (1.0 - (d - 1.0) / 0.35);
                    }
                }
                v0
            }
        };
        if let Some(sp) = l.spire {
            if value > sp.over {
                value += (value - sp.over) * sp.gain; // the seam: the tallest summits go on through the edge
            }
        }
        let mut y = q(base - amp * value, l.sub);
        if s.grass {
            let k = h2(wi, s.seed + 9);
            if k > 0.93 {
                y -= l.sub * 2.0;
            } else if k > 0.72 {
                y -= l.sub;
            }
        }
        if l.spire.is_some() {
            y = y.max(q(6.0 - c.lift, l.sub)); // a summit ends inside the strip; the strip's own top never cuts it
        }
        l.ridge[i] = y as f32;
        if s.cap != 0.0 {
            l.cap_at[i] = ((0.5 + 0.7 * n1(w * 0.09, s.seed + 31)) * s.cap * c.height * l.fs) as f32;
            if s.shape == LandShape::Cone {
                // snow lies by height, in streaks
                l.cap_at[i] = (base - amp * 0.95 + s.cap * amp * (0.7 + 0.7 * n1(f64::from(ii) * 0.6, s.seed + 31)) - y).max(0.0) as f32;
            }
        }
    }
    if let Some(marks) = s.marks.filter(|m| !m.is_empty()) {
        // one stretch of road in two has something standing on it
        l.mark_col.fill(-1);
        let stretch = if s.every != 0 { s.every } else { 190 };
        let lo = floor_div(l.off_i.wrapping_sub(20), stretch);
        let hi = floor_div(l.off_i.wrapping_add(ni).wrapping_add(20), stretch);
        for slot in lo..=hi {
            if s.every == 0 && h2(slot, s.seed + 500) < 0.74 - 0.12 * c.level as f64 {
                continue;
            }
            let pick = ((h2(slot, s.seed + 502) * marks.len() as f64) as usize).min(marks.len() - 1);
            let Some(pat) = scenes::stamp(marks[pick]) else { continue };
            let pat_w = pat.first().map_or(0, |r| r.len()) as i32;
            if pat_w == 0 {
                continue;
            }
            let first = slot
                .wrapping_mul(stretch)
                .wrapping_add(if s.every != 0 { 6 } else { 24 })
                .wrapping_add((h2(slot, s.seed + 501) * (f64::from(stretch) * 0.45).min(60.0)) as i32)
                .wrapping_sub(l.off_i);
            let unit = l.stamp();
            let width_pt = f64::from(pat_w) * unit;
            let blocks = (width_pt / l.sub).ceil() as i32;
            let mid = f64::from(first) * l.sub + width_pt / 2.0;
            if let Some((a, b)) = c.clear_marks {
                if mid >= a - 20.0 && mid <= b + 20.0 {
                    continue; // (a festival stands here)
                }
            }
            if c.short && s.avoid > 0.0 && (mid - s.avoid_at * c.width).abs() < s.avoid * c.width {
                continue; // not built over the mountain
            }
            let foot = l.ridge[l.at(i64::from(first) + i64::from(blocks >> 1))];
            for k in 0..blocks {
                let at = i64::from(first) + i64::from(k);
                if (0..n as i64).contains(&at) {
                    let at = at as usize;
                    l.mark_col[at] = (pat_w - 1).min(((f64::from(k) + 0.5) * l.sub / unit).floor() as i32);
                    l.mark_top[at] = (f64::from(foot) - pat.len() as f64 * unit) as f32;
                    l.mark_pat[at] = Some(pat);
                }
            }
        }
    }
    if let Some(trees) = l.trees {
        // a tree stands where the world says so; its crown spans a few blocks either side
        l.tree_y.fill(1e9);
        let reach = 3i32;
        for i in -reach..ni + reach {
            let wi = i.wrapping_add(l.off_i);
            if wi & 1 != 0 || h2(wi >> 1, s.seed + 40) < l.sparse {
                continue;
            }
            let root = l.ridge[l.at(i64::from(i))];
            let tall = 1.0 + h2(wi >> 1, s.seed + 41);
            for k in -reach..=reach {
                let at = i + k;
                if (0..ni).contains(&at) {
                    let at = at as usize;
                    let rise = if trees == TreeKind::Pine { 14.0 + 10.0 * tall } else { 16.0 + 6.0 * tall };
                    l.tree_y[at] = (f64::from(root) - rise * u) as f32;
                    l.tree_dx[at] = k;
                    l.tree_tall[at] = tall as f32;
                }
            }
        }
    }
    // The highest point this layer can reach: its ridge, the crowns of its trees, the tops of what stands on its road.
    let mut top = f32::MAX;
    for i in 0..n {
        if l.ridge[i] < top {
            top = l.ridge[i];
        }
        let crown = f64::from(l.tree_y[i]) - 30.0 * u;
        if l.tree_y[i] < 1e8 && crown < f64::from(top) {
            top = crown as f32;
        }
        if l.mark_col[i] >= 0 && l.mark_top[i] < top {
            top = l.mark_top[i];
        }
    }
    l.min_y = f64::from(top) - 2.0 * f64::from(l.cell);
}

fn prepare_skyline(l: &mut Layer, c: &LandCtx) {
    let base = l.base_y;
    let amp = l.amp * c.height * l.fs;
    let s = l.spec;
    let cellf = f64::from(l.cell);
    for i in 0..l.n {
        let wi = (i as i32).wrapping_add(l.off_i);
        let b = floor_div(wi, s.bw);
        let mut tall = if h2(b, s.seed + 3) < 0.16 { 0.14 } else { 0.32 + 0.68 * h2(b, s.seed) };
        if let Some(sp) = l.spire {
            if tall > sp.over {
                tall += (tall - sp.over) * sp.gain; // the seam: a tower or two
            }
        }
        let mut y = q(base - amp * tall, cellf);
        let o = wi.wrapping_sub(b.wrapping_mul(s.bw));
        if s.landmarks != 0.0 {
            // a few towers whose outline everyone knows
            let kind = if h2(b, s.seed + 77) < s.landmarks { 1 + (h2(b, s.seed + 78) * 3.0).floor() as i32 } else { 0 };
            if kind != 0 {
                y = q(base - amp * (0.84 + 0.3 * h2(b, s.seed + 79)), cellf);
                y += match kind {
                    1 => f64::from((3 - o.min(s.bw - 1 - o)).max(0)) * cellf, // a crown that steps in
                    2 => (f64::from(o) * 5.0 / f64::from(s.bw)).floor() * cellf - if o < 2 { 2.0 * cellf } else { 0.0 }, // a blade cut on the slant, with two masts
                    _ => {
                        // a needle
                        if (o - (s.bw >> 1)).abs() < 1 {
                            -4.0 * cellf
                        } else if o < 2 || o > s.bw - 3 {
                            cellf
                        } else {
                            0.0
                        }
                    }
                };
            }
        }
        if h2(b, s.seed + 8) > 0.66 && o == (s.bw >> 1) {
            y -= cellf * 1.5; // an aerial
        }
        if l.spire.is_some() {
            y = y.max(q(4.0 - c.lift, l.sub)); // a tower ends inside the strip
        }
        l.ridge[i] = y as f32;
    }
    let lowest = l.ridge.iter().copied().fold(f32::INFINITY, f32::min);
    l.min_y = f64::from(lowest) - 2.0 * cellf;
}
