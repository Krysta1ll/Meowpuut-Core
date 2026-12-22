//! Core deterministic 字景 `Engine`: configuration, layer preparation, sub-block sampling,
//! cell evaluation, incremental 4×4 web sweep, keyboard 12-fps / ambient stepping, and
//! per-key WCAG contrast verification. Zero heap allocation on the per-frame path.

use crate::atlas::{script_for, AtlasCatalog, Hue, Palette, PaletteMode, PoolId};
use crate::cats::{CatFace, CatId, StampId};
use crate::fx::{
    self, bayer, div, fbm1, floor_fx, floor_i32, from_i32, h2, hypot, mod_fx, mul, n1, n2, pow, q,
    rat, round_i32, round_ties_away_i32, sin, sqrt, trunc_i32, Fx, HALF, ONE,
};
use crate::grid::{
    MpzCatView, MpzCell, MpzKeyContrast, MpzKeyRect, MpzLayerMeta, MpzMotionState, MpzPassRange,
    MpzQuad, MpzRowMeta, MPZ_CELL_ACTIVE, MPZ_CELL_BODY, MPZ_CELL_COVER, MPZ_CELL_SHADE,
    MPZ_CELL_SOLID,
};
use crate::scenes::{
    build_scene, web_frame, BuiltScene, DeviceClass, GroundKind, GroundSpec, JourneyPool,
    JourneyWalk, LandShape, LayerKind, LayerSpec, SceneId, SignBank, SpireSpec, TreeKind, WebFrame,
};

pub const FPS: i32 = 12;
pub const FINE: i32 = 2;
pub const FORM_TICKS: i32 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GroundMode {
    Paper = 0,
    Clear = 1,
    SolidSystem = 2,
    VeilPaper = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutConfig {
    WebHero {
        css_w: i32,
        css_h: i32,
        dpr_milli: i32,
        force_class: Option<DeviceClass>,
    },
    KeyboardStrip {
        width_milli: i32,
        height_milli: i32,
        bar_top_milli: i32,
        bar_height_milli: i32,
        row_centers_milli: [i32; 4],
        row_count: usize,
        legend_half_milli: i32,
        seam_inset_milli: i32,
        seam_lift_milli: i32,
        seam_drop_milli: i32,
        has_seam: bool,
        candidates: bool,
    },
}

impl LayoutConfig {
    pub const fn default_ios_keyboard() -> Self {
        Self::KeyboardStrip {
            width_milli: 393_000,
            height_milli: 298_000,
            bar_top_milli: 34_000,
            bar_height_milli: 46_000,
            row_centers_milli: [109_000, 163_000, 217_000, 271_000],
            row_count: 4,
            legend_half_milli: 10_500,
            seam_inset_milli: 0,
            seam_lift_milli: 0,
            seam_drop_milli: 0,
            has_seam: false,
            candidates: false,
        }
    }

    #[inline]
    pub const fn is_web(&self) -> bool {
        matches!(self, Self::WebHero { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub dark: bool,
    pub still: bool,
    pub poster: bool,
    pub level: Option<u8>,
    pub deep: bool,
    pub heavy: bool,
    pub safe: bool,
    pub mono: bool,
    pub plain_night: bool,
    pub no_light: bool,
    pub no_frame: bool,
    pub cats: bool,
    pub continuous_ambient: bool,
    pub fore_milli: Option<i32>,
    pub ground_mode: GroundMode,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            dark: false,
            still: false,
            poster: false,
            level: None,
            deep: true,
            heavy: false,
            safe: false,
            mono: false,
            plain_night: false,
            no_light: false,
            no_frame: false,
            cats: true,
            continuous_ambient: false,
            fore_milli: None,
            ground_mode: GroundMode::Paper,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct RuntimeLayer {
    pub spec: LayerSpec,
    pub cell: i32,
    pub sub: i32,
    pub m: i32,
    pub n: usize,
    pub off_i: i32,
    pub air: Fx,
    pub fs: Fx,
    pub base_y: Fx,
    pub big: i32,
    pub sparse: Fx,
    pub spire: Option<SpireSpec>,
    pub ridge: Vec<Fx>,
    pub cap_at: Vec<Fx>,
    pub tree_y: Vec<Fx>,
    pub tree_dx: Vec<i8>,
    pub tree_tall: Vec<Fx>,
    pub mark_col: Vec<i16>,
    pub mark_top: Vec<Fx>,
    pub mark_pat: Vec<Option<StampId>>,
    pub apex: Vec<Fx>,
}

impl RuntimeLayer {
    pub fn new(
        spec: LayerSpec,
        w_fx: Fx,
        level: u8,
        fs: Fx,
        base_y: Fx,
        deep: bool,
        heavy: bool,
        airy: bool,
    ) -> Self {
        let lv = level.min(3) as usize;
        let raw_sized = match lv {
            0 => spec.cell + 4,
            1 => spec.cell + 2,
            2 => spec.cell.min(6),
            _ => 4,
        };
        let cell = if !heavy {
            raw_sized
        } else if raw_sized == 10 {
            8
        } else if raw_sized == 6 {
            4
        } else {
            raw_sized
        };
        let sub = if deep && !heavy && (cell % FINE == 0) { FINE } else { (cell / 2).max(1) };
        let m = (cell / sub).max(1);
        let n = (fx::ceil_i32(div(w_fx, from_i32(sub))) + 2 + if m > 2 { m } else { 0 }).max(4) as usize;
        let air = if !(heavy || airy) || spec.pool == PoolId::Dust || spec.speed >= rat(45, 100) {
            0
        } else if spec.speed >= rat(15, 100) {
            if deep { rat(14, 100) } else { rat(8, 100) }
        } else if deep {
            rat(30, 100)
        } else {
            rat(20, 100)
        };
        let big = if deep || lv >= 2 { 2 } else { 1 };
        let sparse = if spec.sparse > 0 {
            spec.sparse - mul(rat(4, 100), from_i32(lv as i32 - 2))
        } else {
            0
        };
        Self {
            spec,
            cell,
            sub,
            m,
            n,
            off_i: 0,
            air,
            fs,
            base_y,
            big,
            sparse,
            spire: None,
            ridge: vec![0; n],
            cap_at: vec![0; n],
            tree_y: vec![from_i32(1_000_000); n],
            tree_dx: vec![0; n],
            tree_tall: vec![0; n],
            mark_col: vec![-1; n],
            mark_top: vec![0; n],
            mark_pat: vec![None; n],
            apex: vec![0; n],
        }
    }

    #[inline]
    pub fn ridge_at(&self, x: Fx) -> Fx {
        let idx = floor_i32(div(x, from_i32(self.sub))).clamp(0, (self.n as i32) - 1) as usize;
        self.ridge[idx]
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct SampleOut {
    pub lit: bool,
    pub acc: bool,
    pub rim: bool,
    pub sign: u16,
    pub prio: i32,
    pub pool: u8,
    pub hue_rgb: Option<u32>,
    pub hard: bool,
    pub bare: bool,
    pub shade: Fx,
    pub ox: i32,
}

impl SampleOut {
    #[inline]
    pub fn reset(&mut self, pool: PoolId) {
        *self = Self { pool: pool as u8, ..Default::default() };
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GroundRowSpec {
    pub y: i32,
    pub cell: i32,
    pub m: i32,
    pub sub: i32,
    pub row: i32,
    pub g0: Fx,
    pub speed: Fx,
    pub base_off: i32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Mote {
    pub glyph_id: u16,
    pub x: Fx,
    pub y: Fx,
    pub top: Fx,
    pub rise: Fx,
    pub life: i32,
    pub t: i32,
    pub sky: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct CatLane {
    pub init: bool,
    pub y: Fx,
    pub from: Fx,
    pub to: Fx,
    pub lane: usize,
}

pub struct Engine {
    pub(crate) layout: LayoutConfig,
    pub(crate) appearance: Appearance,
    pub(crate) pal: Palette,
    pub(crate) cls: DeviceClass,
    pub(crate) wf: WebFrame,
    pub(crate) scene: BuiltScene,
    pub(crate) forced_scene: Option<SceneId>,
    pub(crate) journey: JourneyWalk,
    pub(crate) level: u8,
    pub(crate) cat_px: Fx,
    pub(crate) w_fx: Fx,
    pub(crate) h_fx: Fx,
    pub(crate) w_i: i32,
    pub(crate) h_i: i32,
    pub(crate) r_scale: Fx,
    pub(crate) fs: Fx,
    pub(crate) fo: Fx,
    pub(crate) walk_is_front: bool,
    pub(crate) walk_idx: usize,
    pub(crate) ground_spec: Option<GroundSpec>,
    pub(crate) ground_y: Fx,
    pub(crate) ground_first: bool,
    pub(crate) disc_x: Option<Fx>,
    pub(crate) disc_y: Fx,
    pub(crate) disc_scale: Fx,
    pub(crate) sun_side: Fx,
    pub(crate) early: bool,
    pub(crate) disc_late: bool,
    pub(crate) lift: Fx,
    pub(crate) inset: Fx,
    pub(crate) drop_edge: Fx,
    pub(crate) gain: Fx,

    pub(crate) front: Vec<RuntimeLayer>,
    pub(crate) back: Vec<RuntimeLayer>,
    pub(crate) sky: RuntimeLayer,
    pub(crate) ground_rows: Vec<GroundRowSpec>,
    pub(crate) ground_row_at: Vec<i32>,
    pub(crate) quiet: Vec<Fx>,
    pub(crate) qw: usize,
    pub(crate) qh: usize,

    // World & clock state
    pub(crate) distance: u64,
    pub(crate) place_at: Fx,
    pub(crate) pos: Fx,
    pub(crate) target: Fx,
    pub(crate) coast: Fx,
    pub(crate) tick: i32,
    pub(crate) epoch: i32,
    pub(crate) epoch_f: Fx,
    pub(crate) clock_ms: i64,
    pub(crate) tap_at_ms: i64,
    pub(crate) last_key: i32,
    pub(crate) last_move: i32,
    pub(crate) step_tick: i32,
    pub(crate) rate: Fx,
    pub(crate) fog: Fx,
    pub(crate) born: i32,
    pub(crate) form_held: Option<Fx>,
    pub(crate) arrive: i32,
    pub(crate) goodnight: i32,
    pub(crate) fish: i32,
    pub(crate) guest: i32,
    pub(crate) crab_debug: bool,
    pub(crate) glitch: i32,
    pub(crate) torn: i32,
    pub(crate) mood: Option<[CatFace; 2]>,
    pub(crate) mood_until: i32,
    pub(crate) hop: bool,
    pub(crate) hopper: Option<CatId>,
    pub(crate) hop_at: i32,
    pub(crate) look: [Option<CatFace>; 2],
    pub(crate) echo: Option<(u16, i32, i32)>,
    pub(crate) gust: Fx,
    pub(crate) fast_since: Option<i32>,
    pub(crate) storm_at: i32,
    pub(crate) burst: Option<(i32, Fx, bool)>,
    pub(crate) perched: [(Fx, Fx); 2],
    pub(crate) perched_len: usize,
    pub(crate) flushed: [(Fx, Fx); 2],
    pub(crate) flushed_len: usize,
    pub(crate) land_at: i32,
    pub(crate) flush_at: i32,
    pub(crate) ripples: [(Fx, Fx, i32); 8],
    pub(crate) ripples_len: usize,
    pub(crate) motes: [Mote; 16],
    pub(crate) motes_len: usize,
    pub(crate) backs: [i32; 16],
    pub(crate) backs_len: usize,
    pub(crate) tail_buf: [u8; 48],
    pub(crate) tail_len: usize,
    pub(crate) lanes: [CatLane; 2],
    pub(crate) mimi_lane: usize,
    pub(crate) mimi_looked: bool,
    pub(crate) last_cat_sig: u64,
    pub(crate) cats_dirty: bool,
    pub(crate) prepared_pos: Option<Fx>,

    // Pre-allocated output & scratch buffers (never grow on per-frame calls)
    pub(crate) cells: Vec<MpzCell>,
    pub(crate) last_change_ms: Vec<i64>,
    pub(crate) dirty_cells: Vec<u32>,
    pub(crate) layers_meta: Vec<MpzLayerMeta>,
    pub(crate) rows_meta: Vec<MpzRowMeta>,
    pub(crate) sweep_units: Vec<(u8, u16, u16)>,
    pub(crate) sweep_cursor: usize,
    pub(crate) quads: Vec<MpzQuad>,
    pub(crate) passes: Vec<MpzPassRange>,
    pub(crate) key_rects: Vec<MpzKeyRect>,
    pub(crate) key_contrasts: Vec<MpzKeyContrast>,
    pub(crate) cat_views: [MpzCatView; 2],
    pub(crate) motion_out: MpzMotionState,
    pub(crate) heavy_tone: Vec<Fx>,
    pub(crate) heavy_pool: Vec<PoolId>,
    pub(crate) heavy_col: Vec<u32>,
    pub(crate) heavy_firm: Vec<u8>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        let _ = AtlasCatalog::get();
        let layout = LayoutConfig::default_ios_keyboard();
        let appearance = Appearance::default();
        let pal = Palette::new(PaletteMode::Rgb555, false, true);
        let cls = DeviceClass::Phone;
        let wf = web_frame(SceneId::Sea, cls);
        let scene = build_scene(SceneId::Sea, false, cls);
        let sky = RuntimeLayer::new(
            LayerSpec::land(6, 0, 0, 0, rat(5, 100), 0, PoolId::Dust, 0),
            from_i32(393),
            2,
            ONE,
            0,
            true,
            false,
            true,
        );
        let empty_mote = Mote { glyph_id: 0, x: 0, y: 0, top: 0, rise: 0, life: 0, t: 0, sky: 0 };
        let mut eng = Self {
            layout: layout.clone(),
            appearance,
            pal,
            cls,
            wf,
            scene,
            forced_scene: Some(SceneId::Sea),
            journey: JourneyWalk::new(JourneyPool::Expanded),
            level: 2,
            cat_px: from_i32(2),
            w_fx: from_i32(393),
            h_fx: from_i32(298),
            w_i: 393,
            h_i: 298,
            r_scale: from_i32(3),
            fs: rat(22, 100),
            fo: 0,
            walk_is_front: true,
            walk_idx: 0,
            ground_spec: None,
            ground_y: from_i32(1_000_000),
            ground_first: false,
            disc_x: None,
            disc_y: 0,
            disc_scale: ONE,
            sun_side: ONE,
            early: false,
            disc_late: false,
            lift: 0,
            inset: 0,
            drop_edge: 0,
            gain: HALF,
            front: Vec::with_capacity(4),
            back: Vec::with_capacity(6),
            sky,
            ground_rows: Vec::with_capacity(256),
            ground_row_at: Vec::with_capacity(1024),
            quiet: Vec::with_capacity(40_000),
            qw: 0,
            qh: 0,
            distance: 0,
            place_at: 0,
            pos: 0,
            target: 0,
            coast: 0,
            tick: 0,
            epoch: 0,
            epoch_f: 0,
            clock_ms: 0,
            tap_at_ms: -1_000_000_000,
            last_key: -1_000_000,
            last_move: 0,
            step_tick: -1_000_000,
            rate: 0,
            fog: ONE,
            born: -1_000_000,
            form_held: None,
            arrive: -1_000_000,
            goodnight: -1_000_000,
            fish: -1_000_000,
            guest: -1_000_000,
            crab_debug: false,
            glitch: -1_000_000,
            torn: -1_000_000_000,
            mood: None,
            mood_until: 0,
            hop: false,
            hopper: None,
            hop_at: 0,
            look: [None, None],
            echo: None,
            gust: 0,
            fast_since: None,
            storm_at: -1_000_000,
            burst: None,
            perched: [(0, 0); 2],
            perched_len: 0,
            flushed: [(0, 0); 2],
            flushed_len: 0,
            land_at: -1_000_000,
            flush_at: -1_000_000,
            ripples: [(0, 0, 0); 8],
            ripples_len: 0,
            motes: [empty_mote; 16],
            motes_len: 0,
            backs: [0; 16],
            backs_len: 0,
            tail_buf: [0; 48],
            tail_len: 0,
            lanes: [CatLane::default(); 2],
            mimi_lane: 0,
            mimi_looked: false,
            last_cat_sig: u64::MAX,
            cats_dirty: true,
            prepared_pos: None,
            cells: Vec::with_capacity(196_608),
            last_change_ms: Vec::with_capacity(196_608),
            dirty_cells: Vec::with_capacity(196_608),
            layers_meta: Vec::with_capacity(16),
            rows_meta: Vec::with_capacity(2048),
            sweep_units: Vec::with_capacity(16_384),
            sweep_cursor: 0,
            quads: Vec::with_capacity(131_072),
            passes: Vec::with_capacity(32),
            key_rects: Vec::with_capacity(64),
            key_contrasts: Vec::with_capacity(64),
            cat_views: [MpzCatView::default(); 2],
            motion_out: MpzMotionState::default(),
            heavy_tone: Vec::with_capacity(65_536),
            heavy_pool: Vec::with_capacity(65_536),
            heavy_col: Vec::with_capacity(65_536),
            heavy_firm: Vec::with_capacity(65_536),
        };
        eng.configure(Some(SceneId::Sea), layout, appearance);
        eng
    }

    #[inline]
    pub fn is_web(&self) -> bool {
        self.layout.is_web()
    }

    #[inline]
    pub(crate) fn airy(&self) -> bool {
        self.appearance.deep && !self.appearance.safe
    }

    #[inline]
    pub(crate) fn night_on(&self) -> bool {
        self.appearance.deep
            && self.appearance.dark
            && !self.appearance.plain_night
            && (self.is_web() || !self.appearance.safe)
    }

    #[inline]
    pub(crate) fn light_on(&self) -> bool {
        self.appearance.deep && !self.appearance.no_light && (self.is_web() || !self.appearance.safe)
    }

    #[inline]
    pub(crate) fn still_on(&self) -> bool {
        self.level == 0 || (self.appearance.still && !self.appearance.poster)
    }

    #[inline]
    pub(crate) fn fy(&self, f: Fx) -> Fx {
        mul(mul(f, self.fs) + self.fo, self.h_fx)
    }

    #[inline]
    pub(crate) fn walk_layer(&self) -> &RuntimeLayer {
        if self.walk_is_front {
            &self.front[self.walk_idx]
        } else {
            &self.back[self.walk_idx]
        }
    }

    #[inline]
    pub(crate) fn form_fx(&self) -> Fx {
        if self.is_web() || self.appearance.still || self.level == 0 || self.appearance.safe {
            return ONE;
        }
        if let Some(h) = self.form_held {
            return h;
        }
        rat((self.tick - self.born) as i64, FORM_TICKS as i64).clamp(0, ONE)
    }

    #[inline]
    pub fn set_key_rects(&mut self, keys: &[MpzKeyRect]) {
        self.key_rects.clear();
        self.key_rects.extend_from_slice(keys);
        self.key_contrasts.resize(keys.len(), MpzKeyContrast::default());
    }

    pub fn set_journey(&mut self, pool: JourneyPool, distance: u64, scroll_milli: Option<i64>) {
        self.journey = JourneyWalk::new(pool);
        self.journey.walk_to(distance);
        self.distance = distance;
        self.place_at = from_i32((distance.min(i32::MAX as u64)) as i32);
        if let Some(sc) = scroll_milli {
            let s = rat(sc, 1_000);
            self.pos = s;
            self.target = s;
        } else {
            self.pos = self.place_at;
            self.target = self.place_at;
        }
        if self.forced_scene.is_none() {
            if let Some(leg) = self.journey.current() {
                if leg.scene != self.scene.id {
                    self.wear_scene(leg.scene);
                }
            }
        }
    }

    pub fn configure(
        &mut self,
        forced_scene: Option<SceneId>,
        layout: LayoutConfig,
        appearance: Appearance,
    ) {
        self.layout = layout;
        self.appearance = appearance;
        self.forced_scene = forced_scene;
        let is_web = self.layout.is_web();
        let tints = if is_web { !appearance.mono } else { !appearance.safe };
        self.pal = Palette::new(
            if is_web { PaletteMode::Srgb8 } else { PaletteMode::Rgb555 },
            appearance.dark,
            tints,
        );
        let active_id = forced_scene.unwrap_or_else(|| {
            if self.journey.reached == 0 {
                self.journey.walk_to(self.distance);
            }
            self.journey.current().map_or(SceneId::Sea, |l| l.scene)
        });
        self.wear_scene(active_id);
        if is_web {
            self.clock_ms = 0;
            self.tap_at_ms = -1_000_000_000;
            self.epoch = 9;
            self.epoch_f = from_i32(9);
            self.pos = from_i32(self.wf.camera);
            self.target = self.pos;
            self.last_move = -2 * FPS;
            self.fog = ONE;
            self.born = -1_000_000;
            self.look = [None, None];
        } else {
            self.fog = ONE;
        }
        self.rebuild_layout_buffers();
    }

    fn wear_scene(&mut self, scene_id: SceneId) {
        let is_web = self.layout.is_web();
        match &self.layout {
            LayoutConfig::WebHero { css_w, css_h, dpr_milli, force_class } => {
                let cls = force_class.unwrap_or_else(|| DeviceClass::classify(*css_w, *css_h));
                self.cls = cls;
                self.wf = web_frame(scene_id, cls);
                let lv = self.appearance.level.unwrap_or_else(|| cls.default_level()).min(3);
                self.level = lv;
                self.cat_px = from_i32(cls.cat_px());
                let zoom_to = cls.zoom_to();
                let zoom = if zoom_to > 0 && *css_w > zoom_to {
                    rat(*css_w as i64, zoom_to as i64)
                } else {
                    ONE
                };
                let wv = round_i32(div(from_i32(*css_w), zoom)).max(1);
                let hv = round_i32(div(from_i32(*css_h), zoom)).max(1);
                self.w_i = wv;
                self.h_i = hv;
                self.w_fx = from_i32(wv);
                self.h_fx = from_i32(hv);
                self.r_scale = mul(rat((*dpr_milli).max(1_000) as i64, 1_000), zoom);
                self.lift = 0;
                self.inset = 0;
                self.drop_edge = 0;
            }
            LayoutConfig::KeyboardStrip {
                width_milli,
                height_milli,
                row_centers_milli,
                row_count,
                legend_half_milli,
                seam_inset_milli,
                seam_lift_milli,
                seam_drop_milli,
                has_seam,
                ..
            } => {
                self.cls = DeviceClass::Phone;
                self.wf = web_frame(scene_id, DeviceClass::Phone);
                self.level = self.appearance.level.unwrap_or(2).min(3);
                self.w_fx = rat((*width_milli).max(1_000) as i64, 1_000);
                self.h_fx = rat((*height_milli).max(1_000) as i64, 1_000);
                self.w_i = fx::ceil_i32(self.w_fx);
                self.h_i = fx::ceil_i32(self.h_fx);
                self.r_scale = from_i32(3);
                if *row_count >= 2 {
                    let room = rat((row_centers_milli[1] - row_centers_milli[0] - 2 * legend_half_milli - 2_500) as i64, 1_000);
                    let px2 = floor_fx(div(room * 2, from_i32(15)));
                    self.cat_px = (px2 / 2).clamp(ONE, from_i32(2));
                } else {
                    self.cat_px = from_i32(2);
                }
                if *has_seam {
                    self.inset = rat(*seam_inset_milli as i64, 1_000);
                    self.lift = rat(*seam_lift_milli as i64, 1_000);
                    self.drop_edge = rat(*seam_drop_milli as i64, 1_000);
                } else {
                    self.inset = 0;
                    self.lift = 0;
                    self.drop_edge = 0;
                }
            }
        }

        let scene = build_scene(scene_id, is_web, self.cls);
        let walk_spec = scene.front.first().or_else(|| scene.back.first()).unwrap();
        let walk_base = walk_spec.base;

        if is_web {
            let ridge_px = from_i32(round_i32(mul(self.h_fx, self.wf.ridge)));
            self.fs = self.wf.fs;
            self.fo = div(ridge_px, self.h_fx) - mul(walk_base, self.fs);
        } else {
            let ridge = if scene.rows {
                self.keyboard_lane0()
            } else {
                self.keyboard_bar_top() + from_i32(6)
            };
            self.fs = if scene.rows { rat(62, 100) } else { rat(22, 100) };
            self.fo = div(ridge, self.h_fx) - mul(walk_base, self.fs);
        }

        let deep = self.appearance.deep;
        let heavy = self.appearance.heavy;
        let airy = self.airy();
        let fs = self.fs;
        let fo = self.fo;
        let h_fx = self.h_fx;
        let w_fx = self.w_fx;
        let lv = self.level;
        let fy = |f: Fx| mul(mul(f, fs) + fo, h_fx);

        self.front.clear();
        for sp in &scene.front {
            self.front.push(RuntimeLayer::new(sp.clone(), w_fx, lv, fs, fy(sp.base), deep, heavy, airy));
        }
        self.back.clear();
        for sp in &scene.back {
            self.back.push(RuntimeLayer::new(sp.clone(), w_fx, lv, fs, fy(sp.base), deep, heavy, airy));
        }
        self.sky = RuntimeLayer::new(
            LayerSpec::land(6, 0, 0, 0, rat(5, 100), 0, PoolId::Dust, 0),
            w_fx,
            lv,
            fs,
            0,
            deep,
            heavy,
            airy,
        );
        self.walk_is_front = !self.front.is_empty();
        self.walk_idx = 0;

        if is_web {
            if let Some(ca) = self.wf.cone_at {
                for l in &mut self.back {
                    if l.spec.shape == LandShape::Cone {
                        l.spec.at = ca;
                        if let Some(sp) = self.wf.spread {
                            l.spec.spread = sp;
                        }
                    }
                }
            }
        } else if scene.rows {
            let w = if self.walk_is_front { &mut self.front[0] } else { &mut self.back[0] };
            w.spec.amp = div(from_i32(6), mul(self.h_fx, self.fs));
            w.spec.haze = div(from_i32(16), mul(self.h_fx, self.fs));
            w.big = 1;
        } else {
            for (idx, l) in self.back.iter_mut().enumerate() {
                if l.spec.amp != 0 {
                    l.spec.amp = mul(l.spec.amp, HALF);
                }
                if !(!self.walk_is_front && idx == 0) {
                    l.spec.trees = None;
                }
            }
            if self.walk_is_front {
                self.front[0].spec.amp = mul(self.front[0].spec.amp, HALF);
                self.front[0].spec.haze = rat(40, 100);
                self.front[0].big = 1;
            } else {
                self.back[0].spec.haze = rat(40, 100);
                self.back[0].big = 1;
            }
        }

        self.ground_spec = if is_web { scene.ground } else { scene.kb_ground.or(scene.ground) };
        self.ground_y = match self.ground_spec {
            None => from_i32(1_000_000),
            Some(g) => {
                if is_web {
                    q(fy(g.top), from_i32(4)).clamp(0, self.h_fx)
                } else {
                    q(fy(walk_base) + from_i32(if scene.rows { 6 } else { 10 }), from_i32(4))
                }
            }
        };
        self.ground_first = !is_web && scene.kb_first;

        self.disc_scale = if is_web { self.wf.disc } else { ONE };
        if let Some(d) = scene.sky.disc {
            if is_web {
                self.disc_x = Some(mul(self.wf.sun_x, self.w_fx));
                self.disc_y = mul(self.wf.sun_y, self.h_fx);
                self.sun_side = if self.wf.sun_x < HALF { -ONE } else { ONE };
                self.early = d.earth;
                self.disc_late = true;
            } else {
                let r_px = mul(d.r, self.h_fx);
                self.disc_x = Some(mul(d.x, self.w_fx));
                self.disc_y = if d.crescent {
                    from_i32(14)
                } else if scene.rows {
                    fy(d.y)
                } else {
                    fy(walk_base) + mul(r_px, if d.r >= rat(25, 100) { rat(58, 100) } else { rat(20, 100) })
                };
                self.sun_side = if d.x < HALF { -ONE } else { ONE };
                self.early = d.earth;
                self.disc_late = !scene.rows || self.early;
                if self.keyboard_has_seam() && !self.appearance.safe {
                    if let Some(sp) = scene.seam.spire {
                        if sp.back < self.back.len() {
                            self.back[sp.back].spire = Some(sp);
                        }
                    }
                    if scene.seam.rise > 0 {
                        self.disc_y -= scene.seam.rise.min(self.lift);
                    }
                    let disc_r = mul(mul(d.r, self.h_fx), self.disc_scale);
                    if scene.rows && !d.crescent {
                        self.disc_y = self.disc_y.max(disc_r + from_i32(2));
                    }
                    if self.inset > 0 && d.crescent {
                        self.disc_scale = rat(80, 100);
                        let r2 = mul(mul(d.r, self.h_fx), self.disc_scale);
                        self.disc_y = from_i32(19).max(r2 + from_i32(2));
                    }
                }
            }
        } else {
            self.disc_x = None;
            self.disc_y = 0;
            self.sun_side = ONE;
            self.early = false;
            self.disc_late = is_web || !scene.rows;
            if !is_web && self.keyboard_has_seam() && !self.appearance.safe {
                if let Some(sp) = scene.seam.spire {
                    if sp.back < self.back.len() {
                        self.back[sp.back].spire = Some(sp);
                    }
                }
            }
        }

        let w_layer = self.walk_layer();
        self.gain = if !deep {
            ONE
        } else if w_layer.spec.speed > 0 {
            let k = if w_layer.cell <= 4 { 2 } else { 1 };
            div(from_i32(k * w_layer.cell), mul(from_i32(24), w_layer.spec.speed))
        } else {
            HALF
        };
        self.scene = scene;
        self.lanes = [CatLane::default(); 2];
        self.prepared_pos = None;
        self.build_quiet_mask();
    }

    pub(crate) fn keyboard_bar_top(&self) -> Fx {
        match &self.layout {
            LayoutConfig::KeyboardStrip { bar_top_milli, .. } => rat(*bar_top_milli as i64, 1_000),
            LayoutConfig::WebHero { .. } => from_i32(34),
        }
    }

    pub(crate) fn keyboard_lane0(&self) -> Fx {
        match &self.layout {
            LayoutConfig::KeyboardStrip { row_centers_milli, row_count, legend_half_milli, bar_top_milli, .. } => {
                if *row_count >= 2 {
                    rat((row_centers_milli[1] - legend_half_milli - 2_500) as i64, 1_000)
                } else {
                    rat(*bar_top_milli as i64 + 6_000, 1_000)
                }
            }
            LayoutConfig::WebHero { .. } => from_i32(150),
        }
    }

    pub(crate) fn keyboard_has_seam(&self) -> bool {
        match &self.layout {
            LayoutConfig::KeyboardStrip { has_seam, .. } => *has_seam,
            LayoutConfig::WebHero { .. } => false,
        }
    }

    fn build_quiet_mask(&mut self) {
        self.quiet.clear();
        let LayoutConfig::KeyboardStrip {
            row_centers_milli,
            row_count,
            bar_top_milli,
            bar_height_milli,
            candidates,
            ..
        } = &self.layout
        else {
            self.qw = 0;
            self.qh = 0;
            return;
        };
        if self.appearance.safe {
            self.qw = 0;
            self.qh = 0;
            return;
        }
        let mw = (fx::ceil_i32(self.w_fx / 2) + 8).max(1) as usize;
        let mh = (fx::ceil_i32(self.h_fx / 2) + 8).max(1) as usize;
        self.qw = mw;
        self.qh = mh;
        self.quiet.resize(mw * mh, ONE);

        let mut apply_band = |cy: Fx, half: Fx, low: Fx| {
            let cy_seed = trunc_i32(cy);
            for x in 0..mw {
                let xf = from_i32(x as i32);
                let mid = cy + mul(n1(mul(xf, rat(45, 1_000)), cy_seed) - HALF, from_i32(7));
                let reach = half + mul(n1(mul(xf, rat(70, 1_000)), cy_seed + 9) - HALF, from_i32(5));
                let y0 = floor_i32((mid - reach - from_i32(10)) / 2).max(0);
                let y1 = fx::ceil_i32((mid + reach + from_i32(10)) / 2).min(mh as i32 - 1);
                for y in y0..=y1 {
                    let dist = ((from_i32(y * 2 + 1) - mid).abs() - reach).max(0);
                    let v = if dist >= from_i32(9) {
                        ONE
                    } else {
                        low + mul(ONE - low, pow(div(dist, from_i32(9)), rat(14, 10)))
                    };
                    let slot = (y as usize) * mw + x;
                    if v < self.quiet[slot] {
                        self.quiet[slot] = v;
                    }
                }
            }
        };

        for &rc in &row_centers_milli[..(*row_count).min(4)] {
            apply_band(rat(rc as i64, 1_000), from_i32(4), rat(62, 100));
        }
        if *candidates {
            let bar_mid = rat((*bar_top_milli + *bar_height_milli / 2) as i64, 1_000);
            apply_band(bar_mid, from_i32(8), rat(30, 100));
        }
    }
}

impl Engine {
    pub(crate) fn prepare_all_layers(&mut self, pos: Fx) {
        let deep = self.appearance.deep;
        let eps: Fx = if deep { 16 } else { 0 };
        let gain = self.gain;
        let h_fx = self.h_fx;
        let w_fx = self.w_fx;
        let lift = self.lift;
        let lv = self.level;
        for l in self.front.iter_mut().chain(self.back.iter_mut()) {
            let exact = div(mul(mul(pos, gain), l.spec.speed) * 8, from_i32(l.cell)) + eps;
            l.off_i = floor_i32(exact) * l.m;
            Self::prepare_single_layer(l, w_fx, h_fx, lift, lv);
        }
        let sky_exact = div(mul(mul(pos, gain), self.sky.spec.speed) * 8, from_i32(self.sky.cell));
        self.sky.off_i = floor_i32(sky_exact) * self.sky.m;
        if !self.is_web() && self.level == 3 && !self.still_on() {
            self.sky.off_i += self.sky.m * self.epoch.div_euclid(5);
        }
        self.prepared_pos = Some(pos);
    }

    fn prepare_single_layer(l: &mut RuntimeLayer, w_fx: Fx, h_fx: Fx, lift: Fx, level: u8) {
        let s = &l.spec;
        let sub_fx = from_i32(l.sub);
        let cell_fx = from_i32(l.cell);
        match s.kind {
            LayerKind::Stems => return,
            LayerKind::Skyline => {
                let amp = mul(mul(s.amp, h_fx), l.fs);
                for i in 0..l.n {
                    let wi = (i as i32) + l.off_i;
                    let b = wi.div_euclid(s.bw);
                    let mut tall = if h2(b, s.seed + 3) < rat(16, 100) {
                        rat(14, 100)
                    } else {
                        rat(32, 100) + mul(rat(68, 100), h2(b, s.seed))
                    };
                    if let Some(sp) = l.spire {
                        if tall > sp.over {
                            tall += mul(tall - sp.over, sp.gain);
                        }
                    }
                    let mut y = q(l.base_y - mul(amp, tall), cell_fx);
                    if s.landmarks > 0 {
                        let o = wi - b * s.bw;
                        let kind = if h2(b, s.seed + 77) < s.landmarks {
                            1 + trunc_i32(h2(b, s.seed + 78) * 3)
                        } else {
                            0
                        };
                        if kind > 0 {
                            y = q(l.base_y - mul(amp, rat(84, 100) + mul(rat(30, 100), h2(b, s.seed + 79))), cell_fx);
                            match kind {
                                1 => y += from_i32((3 - o.min(s.bw - 1 - o)).max(0) * l.cell),
                                2 => y += from_i32((o * 5).div_euclid(s.bw) * l.cell - if o < 2 { 2 * l.cell } else { 0 }),
                                _ => {
                                    y += if (o - (s.bw >> 1)).abs() < 1 {
                                        from_i32(-4 * l.cell)
                                    } else if o < 2 || o > s.bw - 3 {
                                        cell_fx
                                    } else {
                                        0
                                    };
                                }
                            }
                        }
                    }
                    if h2(b, s.seed + 8) > rat(66, 100) && wi - b * s.bw == (s.bw >> 1) {
                        y -= mul(cell_fx, rat(15, 10));
                    }
                    if l.spire.is_some() {
                        y = y.max(q(from_i32(4) - lift, sub_fx));
                    }
                    l.ridge[i] = y;
                }
            }
            LayerKind::Land => {
                let amp = mul(mul(s.amp, h_fx), l.fs);
                let u = rat(l.cell as i64, 8);
                for i in 0..l.n {
                    let wi = (i as i32) + l.off_i;
                    let w = rat((wi * l.sub) as i64, 4);
                    if s.shape == LandShape::Valley {
                        let x = div(from_i32((i as i32) * l.sub), w_fx);
                        let center = s.valley;
                        let denom = if x < center { center } else { ONE - center };
                        let flank = div((x - center).abs(), denom.max(rat(1, 100))).min(rat(12, 10));
                        let spur = mul(rat(35, 1_000), sin(x * 31 + from_i32(s.seed)))
                            + mul(rat(18, 1_000), sin(x * 75 + from_i32(s.seed)));
                        let lift_v = (pow(flank, rat(79, 100)) + spur).max(0);
                        l.ridge[i] = q(l.base_y - mul(amp, lift_v), sub_fx);
                        continue;
                    }
                    let mut v: Fx = match s.shape {
                        LandShape::Peaks => {
                            let t = mul(w, s.freq) + mul(from_i32(s.seed), rat(37, 100));
                            let k = floor_i32(t);
                            let f = t - floor_fx(t);
                            mul(
                                mul(ONE - (2 * f - ONE).abs(), HALF + mul(HALF, h2(k, s.seed + 5))),
                                rat(85, 100),
                            ) + mul(rat(15, 100), fbm1(mul(w, s.freq) * 5, s.seed + 2))
                        }
                        LandShape::Island => (fbm1(mul(w, s.freq), s.seed) - HALF).max(0) * 2,
                        LandShape::Flat => 0,
                        LandShape::Rolling | LandShape::Valley => fbm1(mul(w, s.freq), s.seed),
                        LandShape::Cone => {
                            let x = from_i32((i as i32) * l.sub) + sub_fx / 2 - mul(s.at, w_fx);
                            l.apex[i] = x;
                            let denom = mul(s.spread, amp).max(ONE);
                            let d = div(x.abs(), denom);
                            let cap_v = if s.crater { rat(90, 100) } else { rat(95, 100) };
                            let mut cone_v = mul(pow((ONE - d).max(0), rat(175, 100)), rat(106, 100)).min(cap_v)
                                + mul(rat(12, 1_000), n1(rat(wi as i64, 2), s.seed));
                            if s.crater && d < rat(85, 1_000) {
                                cone_v -= mul(rat(45, 1_000), ONE - div(d, rat(85, 1_000)));
                            }
                            cone_v
                        }
                        LandShape::Dunes => {
                            let t = mul(w, s.freq) + mul(from_i32(s.seed), rat(37, 100));
                            let k = floor_i32(t);
                            let f = t - floor_fx(t);
                            let sv = if f < s.crest { div(f, s.crest) } else { div(ONE - f, ONE - s.crest) };
                            l.apex[i] = if f >= s.crest { ONE } else { 0 };
                            let smooth = mul(mul(sv, sv), from_i32(3) - 2 * sv);
                            mul(mul(rat(40, 100) + mul(rat(60, 100), h2(k, s.seed + 5)), smooth), rat(90, 100))
                                + mul(rat(10, 100), fbm1(mul(w, s.freq) * 3, s.seed + 2))
                        }
                        LandShape::Mesa => {
                            let t = mul(w, s.freq) + mul(from_i32(s.seed), rat(37, 100));
                            let k = floor_i32(t);
                            let f = t - floor_fx(t);
                            let up = if h2(k, s.seed + 5) > rat(42, 100) {
                                rat(45, 100) + mul(rat(55, 100), h2(k, s.seed + 6))
                            } else {
                                0
                            };
                            let e = (f - rat(20, 100)).min(rat(80, 100) - f);
                            if e >= 0 {
                                mul(up, (rat(30, 100) + div(e, rat(3, 100))).min(ONE))
                            } else {
                                mul(mul(up, rat(30, 100)), (ONE + div(e, rat(10, 100))).max(0))
                            }
                        }
                        LandShape::Craters => {
                            let t = mul(w, s.freq) + mul(from_i32(s.seed), rat(37, 100));
                            let k = floor_i32(t);
                            let f = t - floor_fx(t);
                            let r = rat(12, 100) + mul(rat(16, 100), h2(k, s.seed + 6));
                            let d = div((f - HALF).abs(), r);
                            let mut cv = HALF + mul(rat(25, 100), fbm1(mul(mul(w, s.freq), rat(23, 10)), s.seed));
                            if h2(k, s.seed + 5) > rat(30, 100) {
                                if d < ONE {
                                    cv -= mul(rat(34, 100), ONE - mul(d, d));
                                } else if d < rat(135, 100) {
                                    cv += mul(rat(12, 100), ONE - div(d - ONE, rat(35, 100)));
                                }
                            }
                            cv
                        }
                    };
                    if let Some(sp) = l.spire {
                        if v > sp.over {
                            v += mul(v - sp.over, sp.gain);
                        }
                    }
                    let mut y = q(l.base_y - mul(amp, v), sub_fx);
                    if l.spire.is_some() {
                        y = y.max(q(from_i32(6) - lift, sub_fx));
                    }
                    if s.grass {
                        let k = h2(wi, s.seed + 9);
                        if k > rat(93, 100) {
                            y -= sub_fx * 2;
                        } else if k > rat(72, 100) {
                            y -= sub_fx;
                        }
                    }
                    l.ridge[i] = y;
                    if s.cap > 0 {
                        l.cap_at[i] = mul(
                            HALF + mul(rat(70, 100), n1(mul(w, rat(9, 100)), s.seed + 31)),
                            mul(mul(s.cap, h_fx), l.fs),
                        );
                        if s.shape == LandShape::Cone {
                            l.cap_at[i] = (l.base_y - mul(amp, rat(95, 100))
                                + mul(
                                    mul(s.cap, amp),
                                    rat(70, 100) + mul(rat(70, 100), n1(mul(from_i32(i as i32), rat(6, 10)), s.seed + 31)),
                                )
                                - y)
                                .max(0);
                        }
                    }
                }
                l.mark_col.fill(-1);
                l.mark_pat.fill(None);
                if !s.pinned_marks.is_empty() {
                    for pm in &s.pinned_marks {
                        let rows = pm.stamp.rows();
                        let width = (rows[0].len() as i32) * l.big;
                        let mid = round_i32(div(mul(pm.x, w_fx), sub_fx));
                        let first = mid - (width >> 1);
                        let foot = l.ridge[mid.clamp(0, l.n as i32 - 1) as usize];
                        let top = foot - from_i32((rows.len() as i32) * l.big * l.sub);
                        for k in 0..width {
                            let at = first + k;
                            if at >= 0 && (at as usize) < l.n {
                                let idx = at as usize;
                                l.mark_col[idx] = (k / l.big) as i16;
                                l.mark_top[idx] = top;
                                l.mark_pat[idx] = Some(pm.stamp);
                            }
                        }
                    }
                } else if !s.marks.is_empty() {
                    let stretch = if s.every > 0 { s.every } else { 190 };
                    let lo = (l.off_i - 20).div_euclid(stretch);
                    let hi = (l.off_i + (l.n as i32) + 20).div_euclid(stretch);
                    let thresh = rat(74 - 12 * (level as i64), 100);
                    for slot in lo..=hi.max(lo) {
                        if s.every == 0 && h2(slot, s.seed + 500) < thresh {
                            continue;
                        }
                        let pick = trunc_i32(h2(slot, s.seed + 502) * (s.marks.len() as i64))
                            .clamp(0, s.marks.len() as i32 - 1) as usize;
                        let st = s.marks[pick];
                        let rows = st.rows();
                        let pw = rows[0].len() as i32;
                        let span_lim = from_i32(60).min(mul(from_i32(stretch), rat(45, 100)));
                        let jitter = floor_i32(mul(h2(slot, s.seed + 501), span_lim));
                        let first = slot * stretch + (if s.every > 0 { 6 } else { 24 }) + jitter - l.off_i;
                        let foot_idx = (first + ((pw * l.big) >> 1)).clamp(0, l.n as i32 - 1) as usize;
                        let foot = l.ridge[foot_idx];
                        let top = foot - from_i32((rows.len() as i32) * l.sub * l.big);
                        for k in 0..(pw * l.big) {
                            let at = first + k;
                            if at >= 0 && (at as usize) < l.n {
                                let idx = at as usize;
                                l.mark_col[idx] = (k / l.big) as i16;
                                l.mark_top[idx] = top;
                                l.mark_pat[idx] = Some(st);
                            }
                        }
                    }
                }
                l.tree_y.fill(from_i32(1_000_000));
                if let Some(tk) = s.trees {
                    let reach = 3i32;
                    for i in -reach..((l.n as i32) + reach) {
                        let wi = i + l.off_i;
                        if (wi & 1) != 0 || h2(wi >> 1, s.seed + 40) < l.sparse {
                            continue;
                        }
                        let root = l.ridge[i.clamp(0, l.n as i32 - 1) as usize];
                        let tall = ONE + h2(wi >> 1, s.seed + 41);
                        let crown_h = match tk {
                            TreeKind::Pine => mul(from_i32(14) + tall * 10, u),
                            _ => mul(from_i32(16) + tall * 6, u),
                        };
                        for k in -reach..=reach {
                            let at = i + k;
                            if at >= 0 && (at as usize) < l.n {
                                let idx = at as usize;
                                l.tree_y[idx] = root - crown_h;
                                l.tree_dx[idx] = k as i8;
                                l.tree_tall[idx] = tall;
                            }
                        }
                    }
                }
            }
        }
    }

    pub(crate) fn land_bounds(l: &RuntimeLayer) -> (Fx, Fx) {
        let mut top = from_i32(1_000_000);
        let mut low = from_i32(-1_000_000);
        let u = rat(l.cell as i64, 8);
        for i in 0..l.n {
            top = top.min(l.ridge[i]);
            low = low.max(l.ridge[i]);
            if l.mark_col[i] >= 0 {
                top = top.min(l.mark_top[i]);
            }
            if l.spec.trees.is_some() && l.tree_y[i] < from_i32(100_000) {
                top = top.min(l.tree_y[i] - u * 24);
            }
        }
        (top, low)
    }

    fn rebuild_layout_buffers(&mut self) {
        let pos = self.pos;
        self.prepare_all_layers(pos);

        // Ground rows
        self.ground_rows.clear();
        self.ground_row_at.clear();
        if self.ground_spec.is_some() && self.ground_y < self.h_fx {
            let span = (self.h_fx - self.ground_y).max(ONE);
            let lv = self.level.min(3) as usize;
            let least = [8, 6, 4, 4][lv];
            let most = [12, 10, 8, 8][lv];
            if self.appearance.deep && !self.appearance.heavy {
                let cell = [12, 10, 6, 4][lv];
                let sub = FINE;
                let m = cell / sub;
                let mut yy = self.ground_y;
                let mut at: Fx = 0;
                while yy < self.h_fx + from_i32(cell) {
                    let g0 = div(yy - self.ground_y, span).clamp(0, ONE);
                    self.ground_row_at.push(floor_i32(at));
                    let raw = from_i32(least) + mul(from_i32(most - least + 1), pow(g0, rat(115, 100)));
                    let step_c = (round_i32(raw / 2) * 2).clamp(least, most);
                    at += rat((2 * sub) as i64, step_c as i64);
                    yy += from_i32(sub);
                }
                let mut y_i = round_i32(self.ground_y);
                let mut row = 0i32;
                while from_i32(y_i) < self.h_fx {
                    let g0 = div(from_i32(y_i) + rat(cell as i64, 2) - self.ground_y, span).clamp(0, ONE);
                    let speed = HALF + mul(rat(90, 100), g0);
                    let exact = div(mul(mul(pos, self.gain), speed) * 8, from_i32(cell));
                    let base_off = if self.is_web() { round_i32(exact) } else { round_ties_away_i32(exact) };
                    self.ground_rows.push(GroundRowSpec { y: y_i, cell, m, sub, row, g0, speed, base_off });
                    y_i += cell;
                    row += 1;
                }
            } else {
                let mut y_i = round_i32(self.ground_y);
                let mut row = 0i32;
                while from_i32(y_i) < self.h_fx {
                    let g0 = div(from_i32(y_i) - self.ground_y, span).clamp(0, ONE);
                    let raw = from_i32(least) + mul(from_i32(most - least + 1), pow(g0, rat(115, 100)));
                    let mut cell = (round_i32(raw / 2) * 2).clamp(least, most);
                    if self.appearance.heavy {
                        cell = if cell == 10 { 8 } else if cell == 6 { 4 } else { cell };
                    }
                    let sub = (cell / 2).max(1);
                    let speed = HALF + mul(rat(22, 10), g0);
                    let exact = div(mul(pos, speed) * 8, from_i32(cell));
                    let base_off = if self.is_web() { round_i32(exact) } else { round_ties_away_i32(exact) };
                    self.ground_rows.push(GroundRowSpec { y: y_i, cell, m: 2, sub, row, g0, speed, base_off });
                    y_i += cell;
                    row += 1;
                }
            }
        }

        // Build cell-plane table: [0 = sky, back reversed, ground (before or after back), front reversed]
        self.layers_meta.clear();
        self.rows_meta.clear();
        self.cells.clear();
        self.last_change_ms.clear();
        self.dirty_cells.clear();
        self.sweep_units.clear();
        self.sweep_cursor = 0;

        let is_web = self.is_web();
        let gy_end = round_i32(self.ground_y).min(self.h_i);

        // Helper closure to register a RuntimeLayer cell plane
        let push_layer_plane = |layers_meta: &mut Vec<MpzLayerMeta>,
                                rows_meta: &mut Vec<MpzRowMeta>,
                                cells: &mut Vec<MpzCell>,
                                l: &RuntimeLayer,
                                kind_code: u8,
                                cover: bool,
                                y0_pt: i32,
                                y1_pt: i32,
                                w_i: i32| {
            if y0_pt >= y1_pt {
                return;
            }
            let r0 = if is_web {
                y0_pt.div_euclid(l.cell).max(0)
            } else {
                y0_pt.div_euclid(l.cell)
            };
            let r1 = (y1_pt + l.cell - 1).div_euclid(l.cell);
            let cols = ((w_i + l.cell - 1).div_euclid(l.cell)).min((l.n as i32) / l.m).max(0) as u16;
            if r0 >= r1 || cols == 0 {
                return;
            }
            let li = layers_meta.len() as u8;
            let row_start = rows_meta.len() as u32;
            let cell_start = cells.len() as u32;
            let motion_step = l.off_i.div_euclid(l.m);
            for r in r0..r1 {
                let cs = cells.len() as u32;
                rows_meta.push(MpzRowMeta {
                    layer: li,
                    cell_px: l.cell as u8,
                    sub_div: l.m as u8,
                    weight_code: 0,
                    y: (r * l.cell) as i16,
                    r_index: r as i16,
                    cols,
                    reserved: 0,
                    cell_start: cs,
                    motion_step,
                });
                cells.resize(cells.len() + cols as usize, MpzCell::default());
            }
            let cell_count = (cells.len() as u32) - cell_start;
            let row_count = (rows_meta.len() as u32) - row_start;
            layers_meta.push(MpzLayerMeta {
                kind: kind_code,
                cover: u8::from(cover),
                cell_px: l.cell as u8,
                sub_div: l.m as u8,
                y0: (r0 * l.cell) as i16,
                y1: (r1 * l.cell) as i16,
                cell_start,
                cell_count,
                row_start,
                row_count,
                motion_step,
                slip_q4: 0,
            });
        };

        // 1. Sky
        let sky_y1 = if is_web { gy_end } else { self.h_i };
        let sky_y0 = if is_web { 0 } else { -fx::ceil_i32(div(self.lift, from_i32(self.sky.cell))) * self.sky.cell };
        push_layer_plane(&mut self.layers_meta, &mut self.rows_meta, &mut self.cells, &self.sky, 0, false, sky_y0, sky_y1, self.w_i);

        // Helper for ground plane
        let push_ground_plane = |layers_meta: &mut Vec<MpzLayerMeta>,
                                 rows_meta: &mut Vec<MpzRowMeta>,
                                 cells: &mut Vec<MpzCell>,
                                 ground_rows: &[GroundRowSpec],
                                 deep: bool,
                                 w_i: i32| {
            if ground_rows.is_empty() {
                return;
            }
            let li = layers_meta.len() as u8;
            let row_start = rows_meta.len() as u32;
            let cell_start = cells.len() as u32;
            for gr in ground_rows {
                let cols = ((w_i + gr.cell - 1).div_euclid(gr.cell)).max(0) as u16;
                let w_code = if deep && gr.g0 > HALF {
                    2
                } else if deep && gr.g0 > rat(22, 100) {
                    1
                } else {
                    0
                };
                let cs = cells.len() as u32;
                rows_meta.push(MpzRowMeta {
                    layer: li,
                    cell_px: gr.cell as u8,
                    sub_div: gr.m as u8,
                    weight_code: w_code,
                    y: gr.y as i16,
                    r_index: gr.row as i16,
                    cols,
                    reserved: 0,
                    cell_start: cs,
                    motion_step: gr.base_off,
                });
                cells.resize(cells.len() + cols as usize, MpzCell::default());
            }
            let first = &ground_rows[0];
            let last = &ground_rows[ground_rows.len() - 1];
            layers_meta.push(MpzLayerMeta {
                kind: 4,
                cover: 1,
                cell_px: first.cell as u8,
                sub_div: first.m as u8,
                y0: first.y as i16,
                y1: (last.y + last.cell) as i16,
                cell_start,
                cell_count: (cells.len() as u32) - cell_start,
                row_start,
                row_count: (rows_meta.len() as u32) - row_start,
                motion_step: first.base_off,
                slip_q4: 0,
            });
        };

        if self.ground_first {
            push_ground_plane(&mut self.layers_meta, &mut self.rows_meta, &mut self.cells, &self.ground_rows, self.appearance.deep, self.w_i);
        }

        for bi in (0..self.back.len()).rev() {
            let l = &self.back[bi];
            let (top_b, _) = Self::land_bounds(l);
            let y0 = if is_web {
                if l.spec.kind == LayerKind::Stems { 0 } else { (floor_i32(top_b) - 4).max(0) }
            } else {
                -fx::ceil_i32(div(self.lift, from_i32(l.cell))) * l.cell
            };
            let y1 = if is_web {
                if self.ground_first { self.h_i } else { (gy_end + 4).min(self.h_i) }
            } else {
                self.h_i
            };
            let kc = match l.spec.kind {
                LayerKind::Land => 1,
                LayerKind::Skyline => 2,
                LayerKind::Stems => 3,
            };
            push_layer_plane(&mut self.layers_meta, &mut self.rows_meta, &mut self.cells, l, kc | 0x40 | ((bi as u8) << 3), true, y0, y1, self.w_i);
        }

        if !self.ground_first {
            push_ground_plane(&mut self.layers_meta, &mut self.rows_meta, &mut self.cells, &self.ground_rows, self.appearance.deep, self.w_i);
        }

        for fi in (0..self.front.len()).rev() {
            let l = &self.front[fi];
            let (top_b, _) = Self::land_bounds(l);
            let y0 = if is_web {
                (floor_i32(top_b) - 4).max(0)
            } else {
                -fx::ceil_i32(div(self.lift, from_i32(l.cell))) * l.cell
            };
            let y1 = if is_web {
                if self.scene.kb_ground.is_some() { (gy_end + 4).min(self.h_i) } else { self.h_i }
            } else {
                self.h_i
            };
            let kc = match l.spec.kind {
                LayerKind::Land => 1,
                LayerKind::Skyline => 2,
                LayerKind::Stems => 3,
            };
            push_layer_plane(&mut self.layers_meta, &mut self.rows_meta, &mut self.cells, l, kc | 0x80 | ((fi as u8) << 3), true, y0, y1, self.w_i);
        }

        self.last_change_ms.resize(self.cells.len(), 0);
        self.last_change_ms.fill(0);

        // Build 4×4 shuffled sweep units matching `core.js:397-406`
        if !self.appearance.heavy {
            for (li, lm) in self.layers_meta.iter().enumerate() {
                let mut ri = 0u32;
                while ri < lm.row_count {
                    let rm = &self.rows_meta[(lm.row_start + ri) as usize];
                    let mut col = 0u16;
                    while col < rm.cols {
                        self.sweep_units.push((li as u8, ri as u16, col));
                        col += 4;
                    }
                    ri += 4;
                }
            }
            let mut s: u32 = 1_234_567;
            let len = self.sweep_units.len();
            if len > 1 {
                for i in (1..len).rev() {
                    s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    let j = (s as usize) % (i + 1);
                    self.sweep_units.swap(i, j);
                }
            }
        }
    }
}

#[inline]
pub(crate) const fn fx_to_q8(x: Fx) -> i32 {
    ((x.saturating_add(1i64 << 23)) >> 24) as i32
}

#[inline]
pub(crate) const fn q8_from_i32(v: i32) -> i32 {
    v << 8
}

#[inline]
pub(crate) const fn rgba_pack(rgb: u32, alpha: u8) -> u32 {
    ((rgb & 0x00FF_FFFF) << 8) | (alpha as u32)
}

impl Engine {
    #[inline]
    pub(crate) fn active_epoch(&self) -> Fx {
        if self.is_web() && self.appearance.deep {
            self.epoch_f
        } else {
            from_i32(self.epoch)
        }
    }

    pub(crate) fn finish_sample(&self, mut d: Fx, px: Fx, py: Fx, s: &mut SampleOut) -> Fx {
        if !self.appearance.deep {
            for idx in 0..self.ripples_len {
                let (rx, ry, rt) = self.ripples[idx];
                let dist = hypot(px - rx, mul(py - ry, rat(14, 10)));
                let ring = from_i32((self.tick - rt) * 15);
                if (dist - ring).abs() < from_i32(6) {
                    d = if d > HALF { rat(6, 100) } else { rat(90, 100) };
                    s.lit = true;
                }
            }
        }
        if self.appearance.dark && d > rat(95, 100) && !s.lit {
            d = if s.rim { ONE } else { 0 };
        }
        let form = self.form_fx();
        if form < ONE {
            let lhs = mul(form, rat(14, 10));
            let rhs = mul(div(px, self.w_fx), rat(40, 100))
                + mul(h2(trunc_i32(px) >> 3, (trunc_i32(py) >> 3) + 17), HALF);
            if lhs < rhs {
                return 0;
            }
        }
        d = mul(d, self.fog);
        if !self.is_web() && py > self.h_fx - from_i32(46) {
            let ratio = div(self.h_fx - py, from_i32(46)).clamp(0, ONE);
            d = mul(d, pow(ratio, rat(115, 100)));
        }
        if !self.quiet.is_empty() && !s.lit && !s.hard {
            let qy = (trunc_i32(py) >> 1).clamp(0, self.qh as i32 - 1) as usize;
            let qx = (trunc_i32(px) >> 1).clamp(0, self.qw as i32 - 1) as usize;
            d = mul(d, self.quiet[qy * self.qw + qx]);
        }
        d
    }

    #[inline]
    fn apply_tint(pal: Palette, s: &mut SampleOut, h: Option<Hue>, lit: bool) -> bool {
        if let Some(rgb) = pal.hue(h) {
            s.acc = true;
            s.hue_rgb = Some(rgb);
            if lit {
                s.lit = true;
            }
            true
        } else {
            false
        }
    }

    pub(crate) fn sample_land(&self, l: &RuntimeLayer, i_raw: usize, py: Fx, s: &mut SampleOut) -> Fx {
        let i = i_raw.min(l.n - 1);
        let sp = &l.spec;
        let top = l.ridge[i];
        let sub_fx = from_i32(l.sub);
        let cell_fx = from_i32(l.cell);
        let u = rat(l.cell as i64, 8);
        s.pool = sp.pool as u8;
        s.ox = (i as i32) + l.off_i;

        if l.mark_col[i] >= 0 {
            if let Some(stamp) = l.mark_pat[i] {
                s.hard = true;
                let pat = stamp.rows();
                let row = floor_i32(div(py - l.mark_top[i], from_i32(l.sub * l.big)));
                let mc = l.mark_col[i] as usize;
                let ch = if row >= 0 && (row as usize) < pat.len() && mc < pat[row as usize].len() {
                    pat[row as usize][mc]
                } else {
                    b'.'
                };
                match ch {
                    b'X' => {
                        s.prio = 3;
                        if self.appearance.dark {
                            let on = |r: i32, k: i32| -> bool {
                                r >= 0
                                    && (r as usize) < pat.len()
                                    && k >= 0
                                    && (k as usize) < pat[r as usize].len()
                                    && pat[r as usize][k as usize] != b'.'
                            };
                            let mci = mc as i32;
                            s.rim = !(on(row - 1, mci) && on(row + 1, mci) && on(row, mci - 1) && on(row, mci + 1));
                        }
                        return ONE;
                    }
                    b'R' => {
                        s.prio = 3;
                        s.lit = true;
                        s.acc = true;
                        return ONE;
                    }
                    b'o' => {
                        s.prio = 3;
                        if self.appearance.dark {
                            s.lit = true;
                            return ONE;
                        }
                        return rat(1, 100);
                    }
                    b'.' => {
                        s.hard = false;
                    }
                    other => {
                        let own = match other {
                            b'G' => Some(Hue::Green),
                            b'Y' => Some(Hue::Gold),
                            b'B' => Some(Hue::Blue),
                            b'P' => Some(Hue::Pink),
                            b'O' => Some(Hue::Orange),
                            b'C' => Some(Hue::Cyan),
                            b'M' => Some(Hue::Magenta),
                            _ => None,
                        };
                        if let Some(h) = own {
                            s.prio = 3;
                            s.lit = true;
                            s.hue_rgb = self.pal.hue(Some(h));
                            s.acc = s.hue_rgb.is_some() || matches!(other, b'M' | b'C' | b'P');
                            return ONE;
                        }
                        s.hard = false;
                    }
                }
            }
        }

        if let Some(tk) = sp.trees {
            if l.tree_y[i] < from_i32(100_000) && py < top {
                let dx = div(from_i32((l.tree_dx[i] as i32) * l.sub), u);
                let dy = div(py - l.tree_y[i], u);
                let tall = l.tree_tall[i];
                if tk == TreeKind::Pine {
                    let h = dy + tall * 12;
                    if h >= 0 && dy < from_i32(12) && dx.abs() <= mul(h, rat(36, 100)) + ONE {
                        if Self::apply_tint(self.pal, s, self.scene.tint.pine, true) {}
                        return ONE;
                    }
                    if dx == 0 && dy >= from_i32(12) {
                        return ONE;
                    }
                } else {
                    let rr = mul(dx, dx) + mul(dy, dy);
                    let bloom = matches!(tk, TreeKind::Sakura | TreeKind::Maple);
                    let petal_hue = if tk == TreeKind::Sakura {
                        Some(Hue::Pink)
                    } else if tk == TreeKind::Maple {
                        let tier = floor_i32((tall - ONE) * 3).clamp(0, 2);
                        [None, Some(Hue::Orange), Some(Hue::Gold)][tier as usize]
                    } else {
                        None
                    };
                    if self.appearance.deep {
                        let edge = from_i32(81) + tall * 30;
                        if rr > edge {
                            return if dx == 0 && dy > 0 { ONE } else { -ONE };
                        }
                        let fx_i = (i as i32) + l.off_i;
                        let fy_i = floor_i32(div(py, sub_fx));
                        let heart = rr <= from_i32(26) + tall * 10;
                        let close = if heart {
                            rat(70, 100)
                        } else {
                            rat(62, 100) - div(mul(rat(42, 100), rr), edge)
                        };
                        let val = mul(
                            n2(mul(from_i32(fx_i), rat(55, 100)), mul(from_i32(fy_i), rat(55, 100)), sp.seed + 7),
                            rat(72, 100),
                        ) + mul(h2(fx_i, fy_i + sp.seed + 303), rat(28, 100));
                        s.bare = true;
                        if val <= ONE - close {
                            return if dx == 0 && dy > 0 { ONE } else { -ONE };
                        }
                        s.prio = 2;
                        if bloom {
                            s.acc = true;
                            s.lit = true;
                            s.hue_rgb = self.pal.hue(petal_hue);
                        } else if !heart {
                            Self::apply_tint(self.pal, s, self.scene.tint.leaf, true);
                        }
                        return ONE;
                    }
                    if rr <= from_i32(26) + tall * 10 {
                        if bloom {
                            s.acc = true;
                            s.lit = true;
                            s.hue_rgb = self.pal.hue(petal_hue);
                            s.pool = PoolId::Leaf as u8;
                            s.prio = 2;
                            return rat(82, 100);
                        }
                        return ONE;
                    }
                    if rr <= from_i32(81) + tall * 30 {
                        s.pool = PoolId::Leaf as u8;
                        s.prio = 2;
                        if bloom {
                            s.acc = true;
                            s.lit = true;
                            s.hue_rgb = self.pal.hue(petal_hue);
                        } else {
                            Self::apply_tint(self.pal, s, self.scene.tint.leaf, false);
                        }
                        return rat(55, 100);
                    }
                    if dx == 0 && dy > 0 {
                        return ONE;
                    }
                }
            }
        }

        if py < top {
            return -ONE;
        }
        let depth = py - top;
        let check_terrace = |d_in: Fx, s_out: &mut SampleOut| -> Fx {
            if d_in >= 0 && sp.terraces {
                let row = floor_i32(div(depth, sub_fx));
                if row > 2 && row % 10 == 0 && h2((i as i32) >> 2, row) > rat(16, 100) {
                    s_out.pool = PoolId::Grass as u8;
                    s_out.prio = 2;
                    s_out.hue_rgb = self.pal.hue(Some(Hue::Green));
                    s_out.acc = s_out.hue_rgb.is_some();
                    return rat(79, 100);
                }
            }
            d_in
        };

        if depth < sub_fx {
            s.rim = true;
            if sp.shape == LandShape::Cone {
                s.hard = true;
            }
            if sp.lava && l.apex[i].abs() < mul(rat(10, 100), mul(sp.spread, mul(mul(sp.amp, self.h_fx), l.fs))) {
                s.acc = true;
                s.lit = true;
                s.hue_rgb = self.pal.hue(Some(Hue::Gold));
            }
            if sp.edge < rat(90, 100) {
                let lean = l.ridge[(i + 2).min(l.n - 1)] - l.ridge[i.saturating_sub(2)];
                let thr = mul(sub_fx, rat(60, 100));
                s.pool = if lean < -thr {
                    PoolId::Rise as u8
                } else if lean > thr {
                    PoolId::Fall as u8
                } else {
                    PoolId::Flat as u8
                };
                s.prio = 2;
            }
            return check_terrace(sp.edge, s);
        }

        if sp.lava {
            let a = div(l.apex[i] * 3, depth + from_i32(6))
                + mul(rat(22, 100), sin(mul(depth, rat(85, 1_000)) + from_i32(sp.seed)));
            let n = if self.is_web() { round_i32(a) } else { round_ties_away_i32(a) };
            let reach = mul(
                rat(30, 100) + mul(rat(60, 100), h2(n, sp.seed + 61)),
                mul(mul(sp.amp, self.h_fx), l.fs),
            );
            let off = (a - from_i32(n)).abs();
            if n.abs() <= 2
                && h2(n, sp.seed + 62) > rat(25, 100)
                && depth < reach
                && off < rat(5, 100) + mul(rat(17, 100), ONE - div(depth, reach.max(ONE)))
            {
                s.acc = true;
                s.lit = true;
                s.prio = 3;
                s.pool = PoolId::Wave as u8;
                s.hue_rgb = if depth > mul(reach, rat(78, 100)) {
                    None
                } else {
                    self.pal.hue(Some(if off < rat(6, 100) { Hue::Gold } else { Hue::Orange }))
                };
                return check_terrace(rat(92, 100), s);
            }
        }

        if sp.grass && depth < mul(cell_fx, rat(16, 10)) {
            s.pool = PoolId::Grass as u8;
            s.prio = 1;
            Self::apply_tint(self.pal, s, self.scene.tint.grass, false);
            return check_terrace(mul(sp.tone, rat(75, 100)), s);
        }

        if sp.cap > 0 && depth < l.cap_at[i] {
            if self.night_on() {
                s.acc = true;
                s.lit = true;
                s.hue_rgb = Some(self.pal.night_pale());
                s.prio = 1;
                let odd = (((i as i32) + floor_i32(div(py, sub_fx))) & 1) != 0;
                return check_terrace(if odd { rat(96, 100) } else { rat(2, 100) }, s);
            }
            return check_terrace(rat(2, 100), s);
        }

        if sp.shape == LandShape::Dunes && l.apex[i] > 0 && depth < mul(l.base_y - top, rat(90, 100)) {
            s.prio = 1;
            if self.night_on() {
                s.acc = true;
                s.lit = true;
                s.hue_rgb = Some(self.pal.night_pale());
            } else {
                Self::apply_tint(self.pal, s, Some(Hue::Ochre), true);
            }
            let solid_face = ((floor_i32(div(py, sub_fx)) + (i as i32)) & 1) != 0 || depth < sub_fx * 2;
            return check_terrace(if solid_face { rat(94, 100) } else { rat(20, 100) }, s);
        }

        let ox_fx = from_i32(s.ox);
        let mut d = mul(
            sp.tone,
            rat(35, 100) + mul(rat(65, 100), n2(mul(ox_fx, sub_fx * 4 / 100), mul(py, rat(11, 100)), sp.seed)),
        );

        if sp.shape != LandShape::Flat {
            if self.is_web() {
                let relief = sub_fx.max(mul(mul(sp.amp, self.h_fx), l.fs));
                let reach = div(depth, relief).min(ONE);
                let offset = mul(mul(self.sun_side, relief), mul(reach, rat(14, 100) + mul(rat(12, 100), reach)));
                let sec = ((i as i32) - round_i32(div(offset, sub_fx))).clamp(0, l.n as i32 - 1) as usize;
                let lean = div(l.ridge[(sec + 4).min(l.n - 1)] - l.ridge[sec.saturating_sub(4)], sub_fx * 8);
                let facing = mul(mul(lean, self.sun_side), rat(15, 10)).clamp(-ONE, ONE);
                let near = (ONE - div(depth, mul(rat(20, 100), self.h_fx))).max(0);
                let factor = if facing > 0 { rat(70, 100) } else { rat(95, 100) };
                d = mul(d, ONE - mul(mul(factor, facing), near));
                if self.light_on() && sp.shape == LandShape::Cone {
                    let height = div(l.base_y - py, relief).clamp(0, rat(95, 100));
                    let inv = pow(div(height, rat(106, 100)), rat(4, 7));
                    let radius = sub_fx.max(mul(mul(sp.spread, relief), ONE - inv));
                    let nx = div(l.apex[i], radius).clamp(-ONE, ONE);
                    let nz = sqrt((ONE - mul(nx, nx)).max(0));
                    let facet = mul(mul(rat(10, 100), nz), sin(nx * 5 + height * 3 + from_i32(sp.seed)));
                    let sunlight = mul(mul(nx, self.sun_side), rat(86, 100)) + mul(nz, rat(34, 100)) + facet;
                    s.shade = -mul(sunlight, rat(84, 100));
                    d = mul(d, ONE - mul(rat(30, 100), sunlight));
                } else if self.light_on() {
                    s.shade = -mul(facing, (ONE - div(depth, mul(rat(34, 100), self.h_fx))).max(0));
                }
            } else {
                let lean = div(l.ridge[(i + 4).min(l.n - 1)] - l.ridge[i.saturating_sub(4)], sub_fx * 8);
                let facing = mul(mul(lean, self.sun_side), rat(15, 10)).clamp(-ONE, ONE);
                let near = (ONE - div(depth, mul(rat(20, 100), self.h_fx))).max(0);
                let factor = if facing > 0 { rat(70, 100) } else { rat(95, 100) };
                d = mul(d, ONE - mul(mul(factor, facing), near));
                if self.light_on() {
                    s.shade = if sp.shape == LandShape::Cone {
                        if mul(l.apex[i], self.sun_side) < 0 { HALF } else { rat(-40, 100) }
                    } else if depth > mul(rat(34, 100), self.h_fx) {
                        0
                    } else if facing < rat(-20, 100) {
                        mul(-facing, rat(14, 10)).min(ONE)
                    } else if facing > rat(30, 100) {
                        -facing.min(ONE)
                    } else {
                        0
                    };
                }
            }
        }

        if sp.haze > 0 {
            let left = ONE - div(depth, mul(mul(sp.haze, self.h_fx), l.fs));
            if left <= 0 {
                return -ONE;
            }
            d = mul(d, left.max(rat(12, 100)));
        }

        if let Some(h) = sp.hue {
            if h2(s.ox, floor_i32(div(py, cell_fx)) + sp.seed) < sp.hue_share {
                Self::apply_tint(self.pal, s, Some(h), false);
            }
        }

        check_terrace(d.min(rat(97, 100)), s)
    }

    pub(crate) fn sample_skyline(&self, l: &RuntimeLayer, i_raw: usize, py: Fx, s: &mut SampleOut) -> Fx {
        let i = i_raw.min(l.n - 1);
        let sp = &l.spec;
        let top = l.ridge[i];
        if py < top {
            return -ONE;
        }
        let wi = (i as i32) + l.off_i;
        let wc = wi >> 1;
        let floor_n = floor_i32(div(py - top, from_i32(l.cell)));
        s.pool = sp.pool as u8;
        s.ox = wi;
        let flicker = if h2(wc, floor_n) < rat(14, 100) { self.epoch >> 3 } else { 0 };
        let pane = (wc & 1) != 0 && (floor_n & 1) != 0 && h2(wc, floor_n + sp.seed * 7 + flicker) > rat(30, 100);
        if sp.tone >= rat(95, 100) {
            let b = wi.div_euclid(sp.bw);
            if py - top < from_i32(l.sub)
                || l.ridge[i.saturating_sub(1)] > py
                || l.ridge[(i + 1).min(l.n - 1)] > py
                || wi - b * sp.bw == 0
            {
                s.rim = true;
                return ONE;
            }
            let cat = AtlasCatalog::get();
            let heavy_idx = usize::from(self.appearance.heavy);
            let words = match sp.signs {
                SignBank::Street => &cat.street_signs[heavy_idx],
                SignBank::HongKong => &cat.hk_signs[heavy_idx],
            };
            let word = &words[b.rem_euclid(words.len() as i32) as usize];
            let ceil_half = (b * sp.bw + 1).div_euclid(2);
            if h2(b, sp.seed + 21) > HALF && wc == ceil_half + 2 && floor_n >= 1 && (floor_n as usize) <= word.len() {
                s.lit = true;
                s.sign = word[(floor_n - 1) as usize];
                let inks = self.scene.tint.signs;
                if !inks.is_empty() {
                    let h = inks[b.rem_euclid(inks.len() as i32) as usize];
                    Self::apply_tint(self.pal, s, Some(h), false);
                }
                return rat(60, 100);
            }
            if pane && (i & 1) == 0 && (floor_i32(div(py - top, from_i32(l.sub))) & 1) == 0 {
                if self.appearance.dark {
                    s.lit = true;
                    if h2(wc, floor_n + 5) < rat(60, 100) {
                        Self::apply_tint(self.pal, s, self.scene.tint.window, false);
                    }
                    return ONE;
                }
                return rat(1, 100);
            }
            return ONE;
        }
        if pane { rat(3, 100) } else { sp.tone }
    }

    pub(crate) fn sample_stems(&self, l: &RuntimeLayer, i_raw: usize, py: Fx, s: &mut SampleOut) -> Fx {
        let sp = &l.spec;
        let wi = (i_raw as i32) + l.off_i;
        let b = wi.div_euclid(sp.stride);
        if h2(b, sp.seed + 1) < rat(22, 100) {
            return -ONE;
        }
        let o = wi - b * sp.stride;
        let at = 1 + trunc_i32(h2(b, sp.seed) * ((sp.stride - 3) as i64));
        s.pool = sp.pool as u8;
        s.ox = wi;
        if o >= at && o < at + sp.w {
            if o == at {
                s.rim = true;
            }
            if let Some(h) = sp.hue {
                Self::apply_tint(self.pal, s, Some(h), true);
            }
            let period = from_i32(5 * l.cell);
            let node = mod_fx(py + h2(b, sp.seed + 2) * 40, period);
            return if node < from_i32(l.sub) { rat(10, 100) } else { sp.tone };
        }
        if (o - at).abs() <= 3
            && py < mul(self.h_fx, rat(62, 100))
            && h2(wi, trunc_i32(div(py, from_i32(l.cell))) + sp.seed) > rat(86, 100)
        {
            s.pool = PoolId::Blade as u8;
            s.prio = 1;
            if let Some(h) = sp.hue {
                Self::apply_tint(self.pal, s, Some(h), false);
            }
            return rat(30, 100) + mul(rat(30, 100), sp.tone);
        }
        -ONE
    }

    pub(crate) fn sample_sky(&self, l: &RuntimeLayer, i_raw: usize, py: Fx, s: &mut SampleOut) -> Fx {
        let p = &self.scene.sky;
        let sub_fx = from_i32(l.sub);
        let px = from_i32((i_raw as i32) * l.sub) + sub_fx / 2;
        s.pool = PoolId::Dust as u8;
        if let (Some(dx0), Some(disc)) = (self.disc_x, p.disc) {
            if !self.disc_late {
                let r = mul(mul(disc.r, self.h_fx), self.disc_scale);
                let dx = px - dx0;
                let dy = py - self.disc_y;
                let r2 = mul(r, r);
                let in_disc = mul(dx, dx) + mul(dy, dy) <= r2;
                let in_bite = disc.crescent && {
                    let bx = dx - mul(r, HALF);
                    let by = dy + mul(r, rat(15, 100));
                    mul(bx, bx) + mul(by, by) < mul(r2, rat(85, 100))
                };
                if in_disc && !in_bite {
                    s.lit = true;
                    s.acc = disc.sun && !self.appearance.dark;
                    if let Some(h) = disc.hue {
                        Self::apply_tint(self.pal, s, Some(h), false);
                    }
                    return ONE;
                }
            }
        }
        let wi = (i_raw as i32) + l.off_i;
        s.ox = wi;
        if p.clouds > 0 && py < self.fy(p.floor) {
            let k = mul(n2(mul(from_i32(wi), rat(3, 100)), mul(py, rat(10, 100)), 99), rat(70, 100))
                + mul(n2(mul(from_i32(wi), rat(10, 100)), mul(py, rat(28, 100)), 5), rat(30, 100));
            let edge = ONE - mul(rat(42, 100), p.clouds);
            if k > edge {
                s.pool = PoolId::Cloud as u8;
                return (mul(k - edge, rat(22, 10)) + rat(8, 100)).min(rat(42, 100));
            }
        }
        let night = self.night_on();
        let stars = if night {
            self.scene.night.stars.unwrap_or(if p.stars > 0 { p.stars } else { rat(80, 100) })
        } else {
            p.stars
        };
        if stars > 0 && h2(wi >> 1, floor_i32(div(py, from_i32(l.cell))) + 300) > ONE - mul(rat(3, 100), stars) {
            s.lit = true;
            s.pool = PoolId::Star as u8;
            let py_i = trunc_i32(py);
            if night
                && self.level >= 2
                && !self.still_on()
                && h2(wi, py_i + 7) < rat(14, 100)
                && (((self.epoch + trunc_i32(h2(wi, 9) * 8)) >> 2) & 1) != 0
            {
                return rat(58, 100);
            }
            let twinkle = if self.level == 3 && !self.still_on() && (!self.is_web() || !night) {
                (self.epoch >> 2) * 13
            } else {
                0
            };
            return rat(20, 100) + mul(rat(30, 100), h2(wi + twinkle, py_i));
        }
        0
    }

    pub(crate) fn sample_ground(
        &self,
        g_spec: &GroundSpec,
        ux: Fx,
        row: i32,
        g: Fx,
        px: Fx,
        fine: Option<(i32, i32)>,
        s: &mut SampleOut,
    ) -> Fx {
        let calm = !self.is_web();
        let rnd = |x: Fx| if calm { round_ties_away_i32(x) } else { round_i32(x) };
        match g_spec.kind {
            GroundKind::Plain => {
                if !calm {
                    let bend = mul(from_i32(floor_i32(div(self.pos, from_i32(6)))), rat(5, 100));
                    let mid = mul(
                        self.w_fx,
                        rat(46, 100) + mul(rat(16, 100), mul(sin(mul(g, rat(26, 10)) + bend), rat(35, 100) + g)),
                    );
                    let half = from_i32(8) + mul(from_i32(58), mul(g, g)) + mul(from_i32(14), g);
                    let off = (px - mid).abs();
                    if off < half {
                        s.pool = PoolId::Wave as u8;
                        if g_spec.lava {
                            s.acc = true;
                            s.lit = true;
                            return if off > half - rat(45, 10) {
                                ONE
                            } else {
                                rat(55, 100) + mul(rat(40, 100), sin(mul(from_i32(row), rat(21, 10)) + mul(px, rat(5, 100))))
                            };
                        }
                        if off > half - rat(45, 10) {
                            s.rim = true;
                            return ONE;
                        }
                        Self::apply_tint(self.pal, s, self.scene.tint.river, false);
                        return if sin(mul(from_i32(row), rat(21, 10)) + mul(px, rat(5, 100))) > rat(80, 100) {
                            rat(26, 100)
                        } else {
                            rat(1, 100)
                        };
                    }
                }
                s.pool = if g < rat(28, 100) { PoolId::Flat as u8 } else { g_spec.pool as u8 };
                if !calm {
                    let slab = rat(66, 100);
                    if n2(mul(ux, rat(11, 1_000)), mul(from_i32(row), rat(90, 100)), 31) > slab {
                        s.rim = n2(mul(ux, rat(11, 1_000)), mul(from_i32(row - 1), rat(90, 100)), 31) <= slab;
                        return ONE;
                    }
                    let edge = g_spec.mass + mul(rat(16, 100), n1(mul(ux, rat(70, 1_000)), 71) - HALF);
                    if g > edge || (g > edge - rat(12, 100) && h2(round_i32(ux / 4), 5) > rat(55, 100)) {
                        return ONE;
                    }
                }
                let furrow = if sin(
                    mul(from_i32(row), rat(125, 100))
                        + mul(n2(mul(ux, rat(6, 1_000)), mul(from_i32(row), rat(30, 100)), 23), rat(24, 10)),
                ) > rat(15, 100)
                {
                    ONE
                } else {
                    rat(22, 100)
                };
                let base_g = if calm {
                    rat(13, 100) + mul(rat(30, 100), g)
                } else {
                    rat(18, 100) + mul(HALF, g)
                };
                mul(
                    mul(furrow, base_g),
                    rat(55, 100) + mul(rat(45, 100), n2(mul(ux, rat(50, 1_000)), mul(from_i32(row), rat(13, 10)), 17)),
                )
            }
            GroundKind::Sea => {
                s.pool = PoolId::Wave as u8;
                if row == 0 {
                    s.rim = true;
                    return ONE;
                }
                if g < rat(7, 100) {
                    let sx = mul(self.w_fx, rat(84, 100)) - px;
                    let sy = div(g, rat(7, 100));
                    if sx > from_i32(-7) && sx < from_i32(7) && sy < rat(90, 100) && sx.abs() < sy * 7 + HALF {
                        s.rim = true;
                        s.lit = true;
                        return ONE;
                    }
                }
                if g_spec.reflect > 0 && g_spec.reflect <= self.back.len() {
                    let hgt = self.ground_y - self.back[g_spec.reflect - 1].ridge_at(px);
                    let mult = if fine.is_some() { rat(90, 100) } else { rat(62, 100) };
                    let far = div(mul(g, self.h_fx - self.ground_y), ONE.max(mul(hgt, mult)));
                    let thr = if fine.is_some() { rat(10, 100) + mul(HALF, far) } else { rat(22, 100) };
                    if hgt > from_i32(8) && far < ONE && h2(rnd(ux / 4), row) > thr {
                        s.pool = PoolId::Flat as u8;
                        Self::apply_tint(self.pal, s, Some(Hue::Blue), false);
                        return if fine.is_some() { rat(75, 100) - mul(rat(40, 100), far) } else { rat(36, 100) };
                    }
                }
                if let Some(dx0) = self.disc_x {
                    if (px - dx0).abs() < from_i32(8) + g * 70 {
                        let on = if let Some((fc, fr)) = fine {
                            let div_c = 1 + trunc_i32(h2(fr, 5) * 2);
                            let ep = self.active_epoch();
                            let t_slot = floor_i32((ep + h2(fr, 7) * 6) / 6);
                            h2(fc.div_euclid(div_c), fr * 3 + 977 * t_slot) > rat(54, 100) + mul(rat(26, 100), g)
                        } else {
                            h2(rnd(ux / 3), row * 3) > rat(52, 100) + mul(rat(30, 100), g)
                        };
                        if on {
                            s.lit = true;
                            s.acc = !self.appearance.dark;
                            return ONE;
                        }
                    }
                }
                let moving = if self.level >= 2 && !self.still_on() {
                    mul(self.active_epoch(), if self.level == 3 { rat(60, 100) } else { rat(30, 100) })
                } else {
                    0
                };
                let wave = sin(
                    mul(from_i32(row), rat(19, 10))
                        + n2(mul(ux, rat(14, 1_000)), mul(from_i32(row), rat(60, 100)), 3) * 6
                        + moving,
                );
                if wave > rat(45, 100) {
                    if h2(rnd(ux / 6), row) < HALF {
                        Self::apply_tint(self.pal, s, self.scene.tint.water, false);
                    }
                    return rat(30, 100) + mul(rat(36, 100), g);
                }
                rat(3, 100) + mul(rat(10, 100), g)
            }
            GroundKind::Street => {
                s.pool = PoolId::Flat as u8;
                if row == 0 {
                    s.rim = true;
                    return ONE;
                }
                if (g - rat(565, 1_000)).abs() < rat(30, 1_000) && (floor_i32(ux / 36) & 1) != 0 {
                    s.rim = true;
                    return ONE;
                }
                let along = mod_fx(ux, from_i32(900));
                if along < from_i32(110) && g > rat(20, 100) && g < rat(72, 100) && (floor_i32(g * 22) & 1) != 0 {
                    s.lit = true;
                    return rat(56, 100);
                }
                if g < rat(36, 100) && h2(rnd(ux / 7), row * 3) > rat(90, 100) {
                    s.lit = true;
                    s.pool = PoolId::Star as u8;
                    return HALF;
                }
                if h2(rnd(ux / 5), row) > rat(90, 100) {
                    rat(40, 100)
                } else {
                    rat(5, 100) + mul(rat(10, 100), g)
                }
            }
            GroundKind::Regolith => {
                s.pool = PoolId::Dust as u8;
                if (row == 2 || row == 5) && px < mul(self.w_fx, HALF) {
                    let n = rnd(ux / 26);
                    if (ux - from_i32(n * 26)).abs() < from_i32(4) && (n & 1) == i32::from(row == 5) {
                        s.rim = true;
                        return ONE;
                    }
                }
                let k = rnd(ux / 110);
                let u = div(ux - from_i32(k * 110), from_i32(16) + h2(k, 5) * 26);
                let v = div(g - (rat(18, 100) + mul(rat(64, 100), h2(k, 6))), rat(45, 1_000) + mul(rat(60, 1_000), h2(k, 7)));
                let d = mul(u, u) + mul(v, v);
                if h2(k, 8) > rat(30, 100) && d < rat(130, 100) {
                    if d > rat(78, 100) {
                        s.rim = v < rat(20, 100);
                        return if v < rat(20, 100) { ONE } else { rat(34, 100) };
                    }
                    return rat(2, 100);
                }
                if h2(rnd(ux / 5), row * 3) > rat(87, 100) {
                    rat(32, 100)
                } else {
                    rat(4, 100) + mul(rat(7, 100), g)
                }
            }
            GroundKind::Sand => {
                s.pool = if g < rat(30, 100) { PoolId::Dust as u8 } else { PoolId::Flat as u8 };
                if sin(mul(from_i32(row), rat(26, 10)) + n2(mul(ux, rat(8, 1_000)), mul(from_i32(row), rat(35, 100)), 9) * 7) > rat(74, 100) {
                    return rat(16, 100) + mul(rat(20, 100), g);
                }
                if h2(rnd(ux / 4), row * 5) > rat(90, 100) { rat(30, 100) } else { rat(2, 100) }
            }
            GroundKind::Floor => {
                s.pool = PoolId::Blade as u8;
                if g_spec.red && h2(rnd(ux / 5), row + 3) > rat(80, 100) {
                    s.acc = true;
                    s.lit = true;
                    let pick = floor_i32(h2(rnd(ux / 5), row + 9) * 3).clamp(0, 2) as usize;
                    s.hue_rgb = self.pal.hue([None, Some(Hue::Orange), Some(Hue::Gold)][pick]);
                    return rat(70, 100);
                }
                if n2(mul(ux, rat(10, 1_000)), mul(from_i32(row), rat(80, 100)), 31) > rat(72, 100) {
                    return rat(30, 100) + mul(rat(16, 100), g);
                }
                if h2(rnd(ux / 6), row + 7) > rat(90, 100) { rat(26, 100) } else { rat(2, 100) }
            }
            GroundKind::Snow => {
                s.pool = if g < rat(30, 100) { PoolId::Flat as u8 } else { PoolId::Wave as u8 };
                if n2(mul(ux, rat(9, 1_000)), mul(from_i32(row), rat(70, 100)), 31) > rat(68, 100) {
                    return HALF + mul(rat(20, 100), g);
                }
                if sin(mul(from_i32(row), rat(23, 10)) + n2(mul(ux, rat(20, 1_000)), mul(from_i32(row), HALF), 9) * 5) > rat(55, 100) {
                    rat(22, 100) + mul(rat(20, 100), g)
                } else {
                    rat(4, 100)
                }
            }
            GroundKind::Sill => {
                s.pool = g_spec.pool as u8;
                if row.rem_euclid(19) == 2 {
                    return rat(58, 100);
                }
                rat(9, 100) + mul(rat(9, 100), n2(mul(ux, rat(32, 1_000)), mul(from_i32(row), rat(85, 100)), 73))
            }
            GroundKind::Way => {
                let sway = mul(sin(mul(g, rat(22, 10)) + mul(from_i32(floor_i32(self.pos / 6)), rat(5, 100))) * 5, g);
                let t = div(rat(66, 100) - g, rat(66, 100)).clamp(0, ONE);
                let fork = mul(mul(t, t), from_i32(3) - 2 * t);
                let half = from_i32(7) + mul(from_i32(28), mul(g, g)) + mul(from_i32(12), g);
                let mut mid = from_i32(1_000_000);
                for &end in &g_spec.fork_ends {
                    let center = self.w_fx / 2 + sway + mul(mul(end - HALF, self.w_fx), fork);
                    mid = mid.min((px - center).abs());
                }
                if mid < half - rat(45, 10) {
                    s.pool = PoolId::Flat as u8;
                    return if mid < rat(25, 10) + g * 3 && row.rem_euclid(4) < 2 && g > rat(4, 100) {
                        rat(62, 100)
                    } else {
                        rat(1, 100)
                    };
                }
                if mid < half {
                    s.pool = PoolId::Flat as u8;
                    s.rim = true;
                    return ONE;
                }
                s.pool = if g < rat(28, 100) { PoolId::Flat as u8 } else { g_spec.pool as u8 };
                let slab = rat(74, 100) + mul(HALF, g);
                if n2(mul(ux, rat(11, 1_000)), mul(from_i32(row), rat(90, 100)), 31) > slab {
                    s.rim = n2(mul(ux, rat(11, 1_000)), mul(from_i32(row - 1), rat(90, 100)), 31) <= slab;
                    return ONE;
                }
                let furrow = if sin(
                    mul(from_i32(row), rat(125, 100))
                        + mul(n2(mul(ux, rat(6, 1_000)), mul(from_i32(row), rat(30, 100)), 23), rat(24, 10)),
                ) > rat(15, 100)
                {
                    ONE
                } else {
                    rat(22, 100)
                };
                mul(
                    mul(furrow, rat(18, 100) + mul(HALF, g)),
                    rat(55, 100) + mul(rat(45, 100), n2(mul(ux, rat(50, 1_000)), mul(from_i32(row), rat(13, 10)), 17)),
                )
            }
        }
    }
}

const fn u8_to_pool(v: u8) -> PoolId {
    match v {
        0 => PoolId::Bopo,
        1 => PoolId::Hira,
        2 => PoolId::Pinyin,
        3 => PoolId::Kata,
        4 => PoolId::Pixel,
        5 => PoolId::Dust,
        6 => PoolId::Rise,
        7 => PoolId::Fall,
        8 => PoolId::Flat,
        9 => PoolId::Grass,
        10 => PoolId::Leaf,
        11 => PoolId::Wave,
        12 => PoolId::Cloud,
        13 => PoolId::Star,
        14 => PoolId::Snow,
        15 => PoolId::Window,
        16 => PoolId::Rock,
        17 => PoolId::Stem,
        _ => PoolId::Blade,
    }
}

impl Engine {
    fn ground_night_params(&self, kind: GroundKind) -> (Fx, u32) {
        match kind {
            GroundKind::Snow => (rat(62, 100), self.pal.night_pale()),
            GroundKind::Regolith => (HALF, self.pal.night_pale()),
            GroundKind::Sand => (rat(44, 100), self.pal.night_warm()),
            GroundKind::Sea => (rat(28, 100), self.pal.night_air()),
            GroundKind::Plain | GroundKind::Way => (rat(26, 100), self.pal.night_air()),
            GroundKind::Street => (rat(14, 100), self.pal.night_air()),
            GroundKind::Floor | GroundKind::Sill => (rat(20, 100), self.pal.night_air()),
        }
    }

    pub(crate) fn eval_cell(&self, layer_idx: usize, row_in_layer: usize, col: usize) -> MpzCell {
        let lm = &self.layers_meta[layer_idx];
        let rm = &self.rows_meta[lm.row_start as usize + row_in_layer];
        let cell = rm.cell_px as i32;
        let m = rm.sub_div as i32;
        let mm = (m * m) as usize;
        let sub = cell / m;
        let sub_fx = from_i32(sub);
        let cell_fx = from_i32(cell);
        let x_pt = (col as i32) * cell;
        let y_pt = rm.y as i32;

        let mut v = [-ONE; 16];
        let mut pool = PoolId::Dust;
        let mut red_rgb: Option<u32> = None;
        let mut sign_gid: u16 = 0;
        let mut firm = false;
        let mut no_type = false;
        let mut bright = false;
        let mut cell_shade: Fx = 0;
        let mut air: Fx = 0;
        let mut dense: Fx = 0;
        let mut body: Fx = 0;
        let mut body_hue: u32 = self.pal.night_air();
        let mut dim: Fx = 0;
        let night = self.night_on();
        let seed: i32;
        let wx: i32;
        let row_logical: i32;
        let cover = lm.cover != 0;

        if lm.kind == 4 {
            // Ground row
            let gr = &self.ground_rows[row_in_layer];
            let g_spec = self.ground_spec.as_ref().unwrap();
            let span = (self.h_fx - self.ground_y).max(ONE);
            let g0 = gr.g0;
            let deep_fine = self.appearance.deep && !self.appearance.heavy;
            if self.appearance.deep {
                air = if self.is_web() || (self.airy() && !night) {
                    mul(rat(34, 100), mul(ONE - g0, ONE - g0))
                } else {
                    0
                };
                dense = mul(rat(70, 100), mul(g0, g0)) - mul(rat(14, 100), mul(ONE - g0, ONE - g0));
                if deep_fine && night {
                    let (b0, bh) = self.ground_night_params(g_spec.kind);
                    let rnd20 = if self.is_web() {
                        round_i32(mul(b0, ONE - mul(rat(55, 100), g0)) * 20)
                    } else {
                        round_ties_away_i32(mul(b0, ONE - mul(rat(55, 100), g0)) * 20)
                    };
                    body = rat(rnd20 as i64, 20);
                    body_hue = bh;
                    let rnd10 = if self.is_web() {
                        round_i32((rat(60, 100) - mul(rat(40, 100), g0)) * 10)
                    } else {
                        round_ties_away_i32((rat(60, 100) - mul(rat(40, 100), g0)) * 10)
                    };
                    dim = rat(rnd10 as i64, 10);
                }
            }
            let off = rm.motion_step;
            let wide = from_i32(2) - mul(rat(13, 10), g0);
            let mut lit = false;
            let mut spark = false;
            let mut s = SampleOut::default();
            for k in 0..mm {
                let a = (k as i32) % m;
                let b = (k as i32) / m;
                let px = from_i32(((col as i32) * m + a) * sub) + sub_fx / 2;
                let py = from_i32(y_pt + b * sub) + sub_fx / 2;
                s.reset(g_spec.pool);
                let pat_row = if deep_fine {
                    let idx = ((gr.row * m + b) as usize).min(self.ground_row_at.len().saturating_sub(1));
                    self.ground_row_at[idx]
                } else {
                    gr.row * 2 + b
                };
                let fine_arg = if deep_fine {
                    Some(((col as i32) * m + a, gr.row * m + b))
                } else {
                    None
                };
                let g_sub = if deep_fine {
                    div(py - self.ground_y, span).clamp(0, ONE)
                } else {
                    div(py - self.ground_y, span)
                };
                let ux = mul(px - self.w_fx / 2 + from_i32(off * cell), wide);
                let d0 = self.sample_ground(g_spec, ux, pat_row, g_sub, px, fine_arg, &mut s);
                v[k] = self.finish_sample(d0, px, py, &mut s);
                pool = u8_to_pool(s.pool);
                if s.acc {
                    red_rgb = Some(s.hue_rgb.unwrap_or(self.pal.red));
                }
                if s.lit {
                    lit = true;
                    if v[k] >= rat(90, 100) {
                        spark = true;
                    }
                }
            }
            firm = lit;
            if deep_fine {
                no_type = spark;
                bright = spark;
            }
            seed = 40;
            wx = (col as i32) + off;
            row_logical = gr.row;
        } else {
            // Sky / Back / Front layer
            let l: &RuntimeLayer = if lm.kind == 0 {
                &self.sky
            } else if (lm.kind & 0x80) != 0 {
                &self.front[((lm.kind >> 3) & 0x07) as usize]
            } else {
                &self.back[((lm.kind >> 3) & 0x07) as usize]
            };
            let is_sky = lm.kind == 0;
            air = if !self.is_web() && night { 0 } else { l.air };
            if night && !is_sky {
                let near = l.spec.speed >= rat(45, 100);
                let mid = l.spec.speed >= rat(15, 100);
                body = if near { rat(14, 100) } else if mid { rat(32, 100) } else { HALF };
                dim = if near { rat(15, 100) } else if mid { rat(42, 100) } else { rat(68, 100) };
                body_hue = self.pal.night_air();
            } else if night && is_sky {
                body = 0;
                dim = 0;
            }
            let r_idx = rm.r_index as i32;
            let mut best_prio = -1;
            pool = l.spec.pool;
            let mut s = SampleOut::default();
            for k in 0..mm {
                let a = (k as i32) % m;
                let b = (k as i32) / m;
                let i_col = ((col as i32) * m + a).max(0) as usize;
                let py = from_i32((r_idx * m + b) * sub) + sub_fx / 2;
                let px = from_i32((i_col.min(l.n - 1) as i32) * sub) + sub_fx / 2;
                s.reset(l.spec.pool);
                let d0 = if is_sky {
                    self.sample_sky(l, i_col, py, &mut s)
                } else {
                    match l.spec.kind {
                        LayerKind::Land => self.sample_land(l, i_col, py, &mut s),
                        LayerKind::Skyline => self.sample_skyline(l, i_col, py, &mut s),
                        LayerKind::Stems => self.sample_stems(l, i_col, py, &mut s),
                    }
                };
                let px_fin = if self.is_web() {
                    from_i32(((col as i32) * m + a) * sub) + sub_fx / 2
                } else {
                    px
                };
                v[k] = if d0 < 0 { -ONE } else { self.finish_sample(d0, px_fin, py, &mut s) };
                if d0 >= 0 {
                    if d0 >= rat(90, 100) || s.hard || s.rim {
                        firm = true;
                    }
                    if s.bare {
                        no_type = true;
                    }
                    if s.shade.abs() > cell_shade.abs() {
                        cell_shade = s.shade;
                    }
                    if s.prio > best_prio {
                        best_prio = s.prio;
                        pool = u8_to_pool(s.pool);
                    }
                }
                if s.acc && (d0 >= HALF || s.hue_rgb.is_some()) && d0 > rat(2, 100) {
                    red_rgb = Some(s.hue_rgb.unwrap_or(self.pal.red));
                }
                if s.sign != 0 {
                    sign_gid = s.sign;
                }
            }
            seed = l.spec.seed;
            wx = (col as i32) + rm.motion_step;
            row_logical = r_idx;
        }

        let mut out = MpzCell {
            glyph_id: 0,
            layer: layer_idx as u8,
            flags: 0,
            cover_mask: 0,
            body_mask: 0,
            shade_mask: 0,
            solid_mask: 0,
            cell_px: cell as u8,
            sub_div: m as u8,
            font_px: 0,
            weight_code: rm.weight_code,
            cell_x_q8: q8_from_i32(x_pt),
            cell_y_q8: q8_from_i32(y_pt),
            glyph_x_q8: 0,
            glyph_y_q8: 0,
            motion_step: rm.motion_step,
            paper_rgb: self.pal.paper,
            body_rgb: body_hue,
            shade_rgb: 0,
            ink_rgb: self.pal.ink,
            signature: 0,
        };

        let mut mean_sum: Fx = 0;
        let mut top_v: Fx = 0;
        let mut any = false;
        let mut cover_mask: u16 = 0;
        for (k, &vk) in v[..mm].iter().enumerate() {
            if vk >= 0 {
                any = true;
                mean_sum += vk;
                if vk > top_v {
                    top_v = vk;
                }
                if cover {
                    cover_mask |= 1u16 << k;
                }
            }
        }
        if !any {
            out.signature = out.compute_signature();
            return out;
        }
        out.flags |= MPZ_CELL_ACTIVE;
        if cover_mask != 0 {
            out.cover_mask = cover_mask;
            out.flags |= MPZ_CELL_COVER;
        }

        if cover && body > 0 {
            let mut bm_mask = 0u16;
            for (k, &vk) in v[..mm].iter().enumerate() {
                let a = (k as i32) % m;
                let b = (k as i32) / m;
                if vk >= 0 && bayer(wx * m + a, row_logical * m + b) < body {
                    bm_mask |= 1u16 << k;
                }
            }
            if bm_mask != 0 {
                out.body_mask = bm_mask;
                out.flags |= MPZ_CELL_BODY;
            }
        }

        if cover && cell_shade != 0 && (cell_shade > 0 || night) {
            let amt = if self.is_web() {
                mul(cell_shade.abs(), rat(62, 100)).min(rat(62, 100))
            } else if cell_shade.abs() > rat(60, 100) {
                HALF
            } else {
                rat(25, 100)
            };
            out.shade_rgb = if cell_shade > 0 { self.pal.shade_ink() } else { self.pal.night_pale() };
            let mut sm_mask = 0u16;
            for (k, &vk) in v[..mm].iter().enumerate() {
                let a = (k as i32) % m;
                let b = (k as i32) / m;
                if vk >= 0 && vk < rat(90, 100) && bayer(wx * m + a, row_logical * m + b) < amt {
                    sm_mask |= 1u16 << k;
                }
            }
            if sm_mask != 0 {
                out.shade_mask = sm_mask;
                out.flags |= MPZ_CELL_SHADE;
            }
        }

        let mean = mean_sum / (mm as i64);
        if mean < rat(3, 100) {
            out.signature = out.compute_signature();
            return out;
        }

        let base_ink = red_rgb.unwrap_or(self.pal.ink);
        let mut ink = if night && (self.is_web() || body > 0 || dim > 0 || bright) {
            if let Some(r_col) = red_rgb {
                if dim > rat(30, 100) && !firm {
                    let step = if self.is_web() { round_i32(dim * 5) } else { round_ties_away_i32(dim * 5) };
                    self.pal.mix(r_col, self.pal.night_air(), rat(step as i64, 10))
                } else {
                    r_col
                }
            } else {
                let eff_dim = if bright { 0 } else if firm { mul(dim, HALF) } else { dim };
                self.pal.night_ink(eff_dim)
            }
        } else if air > 0 {
            self.pal.mix(base_ink, self.pal.paper, if firm { mul(air, rat(30, 100)) } else { air })
        } else {
            base_ink
        };

        let chosen_pool = script_for(pool, wx, row_logical, seed);
        let f_scale = if sign_gid != 0 { PoolId::Kata.face_scale() } else { chosen_pool.face_scale() };
        let font_px = if self.is_web() {
            round_i32(mul(cell_fx, f_scale))
        } else {
            round_ties_away_i32(mul(cell_fx, f_scale))
        }
        .max(1) as u8;
        out.font_px = font_px;
        out.ink_rgb = ink;

        if sign_gid != 0 {
            out.glyph_id = sign_gid;
            out.glyph_x_q8 = fx_to_q8(from_i32(x_pt) + cell_fx / 2);
            out.glyph_y_q8 = fx_to_q8(from_i32(y_pt) + cell_fx / 2 + HALF);
            out.signature = out.compute_signature();
            return out;
        }

        let form = self.form_fx();
        if top_v >= rat(90, 100) && (form >= ONE || h2(wx, row_logical + seed + 222) < div(form - HALF, rat(40, 100))) {
            let mut sol = 0u16;
            for (k, &vk) in v[..mm].iter().enumerate() {
                if vk >= rat(90, 100) {
                    sol |= 1u16 << k;
                }
            }
            if sol != 0 {
                out.solid_mask = sol;
                out.flags |= MPZ_CELL_SOLID;
            }
            if mean > rat(60, 100) {
                out.signature = out.compute_signature();
                return out;
            }
        }

        if no_type {
            out.signature = out.compute_signature();
            return out;
        }

        let t = div(mean, rat(60, 100)).min(ONE);
        let empty_below = [rat(12, 100), rat(22, 100), rat(30, 100), rat(44, 100)][self.level as usize];
        if h2(wx, row_logical * 13 + seed + 5) > empty_below + mul(rat(95, 100), t) + dense {
            out.signature = out.compute_signature();
            return out;
        }

        let settling = if form < ONE {
            3 + floor_i32(form * (FORM_TICKS as i64)) * 5
        } else {
            0
        };
        let ep = self.active_epoch();
        let turn = floor_i32((ep + h2(wx, row_logical * 5 + seed + 11) * 12) / 12) + settling;
        let cat = AtlasCatalog::get();
        let mut gid: u16;
        let echo_hit = match self.echo {
            Some((eg, et, en))
                if chosen_pool == PoolId::Pinyin
                    && self.tick - et < 30
                    && h2(wx + en * 31, row_logical + seed) < rat(14, 100) =>
            {
                Some(eg)
            }
            _ => None,
        };
        if let Some(eg) = echo_hit {
            gid = eg;
        } else {
            let line = match chosen_pool {
                PoolId::Bopo => Some(&cat.bopo_line[0]),
                PoolId::Pinyin => Some(&cat.pinyin_line[0]),
                _ => None,
            };
            let said = line.and_then(|ln| {
                if ln.is_empty() {
                    None
                } else {
                    Some(ln[(wx + row_logical * 17 + turn * 5).rem_euclid(ln.len() as i32) as usize])
                }
            });
            match said {
                Some(sg) if (cat.ranks[0][chosen_pool as usize][sg as usize] - t).abs() < rat(40, 100) => {
                    gid = sg;
                }
                _ => {
                    gid = cat.pick_glyph(
                        false,
                        chosen_pool,
                        t,
                        h2(wx.wrapping_add(turn.wrapping_mul(7919)), row_logical * 7 + seed + 3),
                    );
                }
            }
        }

        if (self.level >= 2 || self.gust > 0) && !self.still_on() {
            if pool.is_part() || pool == PoolId::Grass {
                let period = from_i32(70) - self.gust * 40;
                let raw_band = mul(from_i32(wx), HALF)
                    + mul(from_i32(row_logical), rat(90, 100))
                    - ep * 2
                    - mul(from_i32(self.tick * 3), self.gust);
                if mod_fx(raw_band, period) < rat(22, 10) + self.gust * 3 {
                    gid = cat.pick_glyph(false, PoolId::Blade, t, h2(wx, row_logical + 3));
                }
            }
            if self.tick < self.glitch && h2(wx + self.tick * 7, row_logical * 3 + seed) < rat(10, 100) {
                let moji = &cat.moji[0];
                let mi = trunc_i32(h2(wx, self.tick + row_logical) * (moji.len() as i64)).clamp(0, moji.len() as i32 - 1) as usize;
                gid = moji[mi];
                ink = self.pal.red;
            }
        }

        out.glyph_id = gid;
        out.ink_rgb = ink;
        let loose = chosen_pool != PoolId::Pixel;
        let gx = if loose {
            from_i32(x_pt) + cell_fx / 2 + mul(mul(h2(wx, row_logical + seed + 91) - HALF, cell_fx), rat(34, 100))
        } else {
            from_i32(x_pt) + cell_fx / 2
        };
        let gy = if loose {
            from_i32(y_pt) + cell_fx / 2 + HALF + mul(mul(h2(wx, row_logical + seed + 57) - HALF, cell_fx), rat(30, 100))
        } else {
            from_i32(y_pt) + cell_fx / 2 + HALF
        };
        out.glyph_x_q8 = fx_to_q8(gx);
        out.glyph_y_q8 = fx_to_q8(gy);
        out.signature = out.compute_signature();
        out
    }

    /// Evaluate every cell across all active cell layers (used on initial build or full keyboard step).
    /// Populates `dirty_cells` with indices whose signature changed.
    pub fn eval_all_cells(&mut self, mark_all_dirty: bool) {
        self.dirty_cells.clear();
        let n_layers = self.layers_meta.len();
        for li in 0..n_layers {
            let row_start = self.layers_meta[li].row_start as usize;
            let row_count = self.layers_meta[li].row_count as usize;
            for ri in 0..row_count {
                let cols = self.rows_meta[row_start + ri].cols as usize;
                let c_start = self.rows_meta[row_start + ri].cell_start as usize;
                for col in 0..cols {
                    let next = self.eval_cell(li, ri, col);
                    let idx = c_start + col;
                    let prev_sig = self.cells[idx].signature;
                    self.cells[idx] = next;
                    if mark_all_dirty || next.signature != prev_sig {
                        self.dirty_cells.push(idx as u32);
                    }
                }
            }
        }
    }

    /// Evaluate a slice of rows `[row_from..row_to)` for incremental Web worker building.
    pub fn eval_rows_range(&mut self, global_row_from: usize, global_row_to: usize) {
        let end = global_row_to.min(self.rows_meta.len());
        for gri in global_row_from..end {
            let rm = self.rows_meta[gri];
            let li = rm.layer as usize;
            let ri = gri - (self.layers_meta[li].row_start as usize);
            let cols = rm.cols as usize;
            let c_start = rm.cell_start as usize;
            for col in 0..cols {
                self.cells[c_start + col] = self.eval_cell(li, ri, col);
            }
        }
    }

    /// Incremental 4×4 neighbourhood sweep for Web Hero (`2,050 ms` per-cell refractory period).
    /// Stops as soon as a 4×4 block yields any changed cell or `max_units` blocks were checked.
    /// Returns `(units_checked, sweep_completed)`.
    pub fn sweep_step(&mut self, max_units: usize) -> (u32, bool) {
        self.dirty_cells.clear();
        let total = self.sweep_units.len();
        if total == 0 {
            return (0, true);
        }
        let mut units_done = 0u32;
        while (units_done as usize) < max_units && self.sweep_cursor < total {
            let (li_u8, ri0_u16, col0_u16) = self.sweep_units[self.sweep_cursor];
            self.sweep_cursor += 1;
            units_done += 1;
            let li = li_u8 as usize;
            let lm = self.layers_meta[li];
            let ri_end = ((ri0_u16 as u32) + 4).min(lm.row_count) as usize;
            for ri in (ri0_u16 as usize)..ri_end {
                let rm = self.rows_meta[lm.row_start as usize + ri];
                let col_end = (col0_u16 + 4).min(rm.cols) as usize;
                let c_start = rm.cell_start as usize;
                for col in (col0_u16 as usize)..col_end {
                    let idx = c_start + col;
                    let cand = self.eval_cell(li, ri, col);
                    if cand.signature != self.cells[idx].signature {
                        let last = self.last_change_ms[idx];
                        if last == 0 || self.clock_ms - last >= 2_050 {
                            self.cells[idx] = cand;
                            self.last_change_ms[idx] = self.clock_ms.max(1);
                            self.dirty_cells.push(idx as u32);
                        }
                    }
                }
            }
            if !self.dirty_cells.is_empty() {
                break;
            }
        }
        let done = self.sweep_cursor >= total;
        if done {
            self.sweep_cursor = 0;
        }
        (units_done, done)
    }
}
