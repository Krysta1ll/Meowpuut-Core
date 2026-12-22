//! The 字景 picture and the world it is the picture of, without a screen (Kotlin
//! `GlyphEngine`): settings go in, key presses and committed text go in, and what
//! comes out is a scene drawn into a [`Sink`] and a frame of what stands in front
//! of the keys.
//!
//! The clock is the caller's: [`Engine::step`] is one tick, twelve a second, and
//! [`Engine::busy`] says whether another is worth taking. Nothing moves and
//! nothing is drawn while it is false, which is how the picture comes to a full
//! stop about twenty seconds after the last key.
//!
//! With depth (on by default, as Android ships), a key that types is a step of
//! the cats: the host calls [`Engine::land`] when the foot comes down, 0.6 of
//! the time since the key before (60 to 160 ms), and the picture is drawn again
//! only when a plane, a row of the ground or what passes has gone a whole cell.
//! What is nearest (the corner, what passes) is its own list,
//! [`Engine::draw_near`], drawn between the land and the cats.

use crate::fore::{self, Near};
use crate::pools::Pools;
use crate::scape::{DiscInfo, Scape, Tear};
use crate::scenes::LayerKind;
use crate::sink::Sink;
use crate::theme::{Colors, Layout, Theme};
use crate::world::{CatId, FrontFrame, World, CAT_SPACE, FPS};

/// What a key press is, for the world: the keys themselves are the keyboard's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Letter,
    Delete,
    Space,
    Return,
    Other,
}

/// The sun or moon the keyboard's own type is cut out of ([`Engine::eclipse`]), in points: a point is in it when it is
/// inside the circle and above `horizon`. There the type is paper and has no halo, so the disc shows round it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eclipse {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    pub horizon: f64,
}

impl Eclipse {
    /// Whether the point (`px`, `py`) is on the disc.
    #[must_use]
    pub fn covers(&self, px: f64, py: f64) -> bool {
        py < self.horizon && (px - self.x).hypot(py - self.y) <= self.r
    }
}

/// One picture and its world.
pub struct Engine {
    pub pools: Pools,
    pub world: World,
    pub scape: Scape,
    layout: Layout,
    has_candidates: bool,
    bar_items: bool,
    bar_label: Option<(f64, f64)>,
    /// Show the two cats (the setting).
    pub show_cats: bool,
    worn: Option<usize>,
    worn_level: i32,
    worn_layout: Option<Layout>,
    dirty_layout: bool,
    /// The whole-cell position of everything at the last picture (see [`Scape::motion_key`]).
    motion_key: i64,
    /// Debug and shots: what passes in front is held at this part of the width.
    pub fore_hold: Option<f64>,
}

impl Engine {
    #[must_use]
    pub fn new(pools: Pools) -> Self {
        Self {
            pools,
            world: World::new(Theme::default()),
            scape: Scape::new(),
            layout: Layout::none(),
            has_candidates: false,
            bar_items: false,
            bar_label: None,
            show_cats: true,
            worn: None,
            worn_level: -1,
            worn_layout: None,
            dirty_layout: true,
            motion_key: 0,
            fore_hold: None,
        }
    }

    /// 縱深 on or off (on as Android ships it; off is the first-version picture).
    pub fn set_deep(&mut self, on: bool) {
        if self.world.theme.deep != on {
            self.world.theme.deep = on;
            self.world.ripples.clear();
            self.world.coast = 0.0;
            self.dirty_layout = true;
            self.world.dirty = true;
        }
    }

    /// Whether the land is laid in strips as Android lays it (on as shipped; see [`Scape::strippable`]).
    pub fn set_strips(&mut self, on: bool) {
        self.scape.strips = on;
        self.world.dirty = true;
    }

    /// The layout the picture is drawn for.
    #[must_use]
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The theme (set it through [`Engine::configure`]).
    #[must_use]
    pub fn theme(&self) -> &Theme {
        &self.world.theme
    }

    /// Where the bar's label stands (left and right, in points): the land thins round it.
    pub fn set_bar_label(&mut self, label: Option<(f64, f64)>) {
        if self.bar_label != label {
            self.bar_label = label;
            self.world.dirty = true;
        }
    }

    /// How far the journey has got, in units: the one number that is kept.
    #[must_use]
    pub fn distance(&self) -> i64 {
        self.world.distance
    }

    /// The picture starts from what has been committed, and in one showing never goes back (`reset` is the one way back).
    pub fn restore(&mut self, distance: i64, reset: bool) {
        let w = &mut self.world;
        w.distance = distance.max(0);
        w.place_at = w.distance;
        let target = w.distance as i32; // (wraps past 2^31 units, as on the other platforms)
        w.target = if reset { target } else { w.target.max(target) };
        w.pos = (if reset { 0.0 } else { w.pos }).max(f64::from(w.target));
        if reset {
            w.coast = 0.0;
        }
        w.journey.step = -1;
        w.scene_changed = true;
        self.dirty_layout = true;
    }

    /// The keyboard was called up again and more has been committed since (iOS `GlyphWorld.caughtUp`): the place goes by
    /// the new distance, and the picture stays where it was (GLYPH-DEPTH.md 5f), with no step taken and nothing laid
    /// out again. A distance not past the world's own changes nothing.
    pub fn caught_up(&mut self, distance: i64) {
        let w = &mut self.world;
        if distance > w.distance {
            w.distance = distance;
            w.place_at = w.place_at.max(distance);
        }
    }

    /// 0 輕量, 1 標準, 2 完整, 3 極致. `opaque`: the system asks for more contrast, so the picture is a plain sheet and nothing moves.
    pub fn configure(&mut self, dark: bool, level: i32, still: bool, opaque: bool, crab: bool) {
        let lv = level.clamp(0, 3);
        let w = &mut self.world;
        if w.theme.level != lv {
            w.theme.level = lv;
            w.ripples.clear();
            self.dirty_layout = true;
        }
        if w.theme.dark != dark {
            w.theme.dark = dark;
            w.dirty = true;
        }
        let reduced = still || opaque;
        if w.theme.still != reduced {
            w.theme.still = reduced;
            w.ripples.clear();
            w.motes.clear();
            w.pos = f64::from(w.target);
            w.dirty = true;
        }
        if w.theme.opaque != opaque {
            w.theme.opaque = opaque;
            w.dirty = true;
        }
        w.crab_allowed = crab;
        w.dirty = true;
    }

    /// The keyboard the picture is drawn behind.
    pub fn set_layout(&mut self, next: &Layout) {
        if *next == self.layout {
            return;
        }
        self.layout = next.clone();
        self.world.cat_space = next.width.min(CAT_SPACE);
        self.dirty_layout = true;
        self.world.dirty = true;
    }

    /// Debug and tests: stay in one place, or `None` to travel again.
    pub fn force(&mut self, scene: Option<usize>) {
        self.world.journey.forced = scene;
        self.world.scene_changed = true;
        self.world.dirty = true;
    }

    /// The candidate bar has candidates on it: the land thins round them, and the name of the place keeps out of their way.
    pub fn set_candidates(&mut self, has: bool) {
        if self.has_candidates != has {
            self.has_candidates = has;
            self.world.dirty = true;
        }
    }

    /// The bar holds anything at all (the idle row's quick marks and its mode label included): the land thins along it
    /// as it does for candidates, so what stands there is read clear of the land (Android 26A035 sets its idle row
    /// apart). The place's name still crosses an idle bar; only candidates keep it off ([`Engine::set_candidates`]).
    pub fn set_bar_items(&mut self, any: bool) {
        if self.bar_items != any {
            self.bar_items = any;
            self.world.dirty = true;
        }
    }

    /// The wall clock, as the caller reads it: `hm` is `hh * 100 + mm` (or -1), `now_ms` milliseconds.
    pub fn set_clock(&mut self, hm: i32, now_ms: i64) {
        self.world.clock_hm = hm;
        self.world.now_ms = now_ms;
    }

    // ---- what the person does -------------------------------------------------------------------

    /// A key went down at (`x`, `y`) in keyboard points. `composing`: a reading is being typed, so a commit follows Space or Return.
    pub fn key(&mut self, kind: Key, x: f64, y: f64, composing: bool, letter: &str) {
        self.key_at(kind, Some((x, y)), composing, letter);
    }

    /// [`Engine::key`] where the place may be withheld (`None`): a secret or sensitive field's key still moves the
    /// world, but nothing in it shows where on the keyboard it was.
    pub fn key_at(&mut self, kind: Key, at: Option<(f64, f64)>, composing: bool, letter: &str) {
        let at = at.filter(|_| self.world.theme.level >= 2 && !self.world.theme.opaque);
        let w = &mut self.world;
        match kind {
            Key::Letter => w.letter(letter, at),
            Key::Delete => w.backspace(at),
            Key::Space => {
                if composing {
                    w.chosen(at);
                } else {
                    w.plain(at, false);
                }
            }
            Key::Return => {
                if composing {
                    w.chosen(at);
                } else {
                    w.plain(at, true);
                }
            }
            Key::Other => w.other(at),
        }
    }

    /// The language key's strip changed the way of typing or the script: that cat hops.
    pub fn cheer(&mut self, cat: CatId) {
        self.world.cheer(cat);
    }

    /// Text was committed (`graphemes` of it). A chosen word rises through the seam, unless the picture is the safe one.
    /// `readable`: the field allows its text to be read for the secret words or shown (false in a password or
    /// no-learning field); `chosen`: a candidate was picked.
    pub fn committed(&mut self, text: &str, graphemes: i32, japanese: bool, readable: bool, chosen: bool) {
        let top = if self.world.theme.opaque { 10.0 } else { 5.0 - self.layout.lift };
        let sky = self.scape.sky_offset();
        let bar = self.layout.bar_top;
        self.world.committed(text, graphemes, japanese, readable, chosen, sky, bar, top);
    }

    /// Debug and tests: hold one moment of the arrival (0..1), or `None` to let it run.
    pub fn hold(&mut self, form: Option<f64>) {
        self.world.form_fix = form;
        self.world.dirty = true;
    }

    /// The candidates now on the bar: birds may settle on their tops.
    pub fn candidates(&mut self, sig: i32, edges: &[f64], text_top: f64) {
        let m = self.world.moment();
        self.world.spectacle.candidates(m, sig, edges, text_top);
        self.world.dirty = true;
    }

    /// Debug: hold one moment of an effect ("storm:6", "burst:5", "run").
    pub fn hold_fx(&mut self, what: Option<&str>) {
        self.world.spectacle.hold(what);
        self.world.dirty = true;
    }

    /// The keyboard was called up: the picture is typed into being.
    pub fn arrive(&mut self) {
        self.world.arrive();
    }

    /// The keyboard went away. Nothing that was typed is remembered.
    pub fn forget(&mut self) {
        self.world.forget();
    }

    // ---- the clock ------------------------------------------------------------------------------

    /// Frames the place for the keyboard. True when it did (the place, the level or the layout is new).
    fn wear(&mut self) -> bool {
        let scene = self.world.scene;
        if Some(scene) == self.worn && self.world.theme.level == self.worn_level && self.worn_layout.as_ref() == Some(&self.layout) && !self.dirty_layout {
            return false;
        }
        self.scape.wear(&self.world.theme, scene, &self.layout);
        self.world.gain = self.scape.walk_gain();
        self.worn = Some(scene);
        self.worn_level = self.world.theme.level;
        self.worn_layout = Some(self.layout.clone());
        self.dirty_layout = false;
        self.world.lanes = None;
        self.world.scene_changed = false;
        self.world.dirty = true;
        true
    }

    /// One tick. True when the picture changed and wants drawing again.
    pub fn step(&mut self) -> bool {
        let first = self.wear();
        let scape = &self.scape;
        let mut changed = self.world.step(&self.layout, scape.rows_framing(), scape.ready(), &|x| scape.ridge_at(x));
        if self.world.theme.deep {
            // What passes in front, left in the picture when the typing stops, goes on out of it by itself (three units a tick).
            if self.rolling() {
                self.world.coast += 3.0;
                self.world.pos_moved = true;
            }
            // The picture moved on, and nothing else changed: it is drawn again only if something has gone a cell.
            if self.world.pos_moved {
                self.world.pos_moved = false;
                let key = self.scape.motion_key(&self.world);
                if key != self.motion_key {
                    self.motion_key = key;
                    changed = true;
                }
            }
        }
        self.wear() || changed || first
    }

    /// The foot comes down (with depth: the host calls this 60 to 160 ms after a key that types): true when the picture is to be
    /// drawn again (a layer, a row of the ground has gone a cell).
    pub fn land(&mut self) -> bool {
        if !self.world.land() {
            return false;
        }
        let key = self.scape.motion_key(&self.world);
        let mut changed = self.world.dirty || self.wear();
        self.world.dirty = false;
        if key != self.motion_key {
            self.motion_key = key;
            changed = true;
        }
        changed
    }

    /// What passes in front is in the picture, the typing has stopped (0.35 s) and it is to go on out by itself.
    fn rolling(&self) -> bool {
        let t = &self.world.theme;
        !t.still
            && !t.opaque
            && t.level >= 1
            && self.world.idle_seconds() >= 0.35
            && fore::has_fore(self.scape.scene_name())
            && fore::visible(fore::passes_at(self.world.fore_run(), 0.0), self.scape.width())
    }

    /// Whether another tick is worth taking. False means the picture is at rest.
    #[must_use]
    pub fn busy(&self) -> bool {
        (!self.world.theme.opaque && self.world.busy()) || self.world.dirty || self.world.scene_changed || (self.world.theme.deep && self.rolling())
    }

    /// What is nearest (see [`Near`]), or `None` without depth or in the safe picture.
    #[must_use]
    pub fn near(&self) -> Option<Near> {
        let t = &self.world.theme;
        if !t.deep || t.opaque {
            return None;
        }
        let s = &self.scape;
        Some(Near {
            scene: s.scene_name(),
            width: s.width(),
            height: s.height(),
            lift: s.lift(),
            dark: t.dark,
            still: t.still,
            level: t.level,
            fog: self.world.fog,
            sun_side: s.light_side(),
            low_light: s.low_light(),
            fore_at: self.fore_hold.map_or_else(|| fore::passes_at(self.world.fore_run(), 0.0), |h| h * s.width()),
            clock_ms: f64::from(self.world.tick) * 1000.0 / f64::from(FPS),
            key_at_ms: f64::from(self.world.last_move) * 1000.0 / f64::from(FPS),
            held: self.fore_hold.is_some(),
        })
    }

    /// What is nearest, as its own list: the corner (unless `front`, the second drawing in front of the cats) and what passes.
    /// Drawn between the land and the cats; nothing above the keyboard's top. Nothing without depth or in the safe picture.
    pub fn draw_near(&mut self, sink: &mut dyn Sink, front: bool) {
        self.wear();
        if let Some(n) = self.near() {
            n.draw(sink, Colors::of(self.world.theme.dark), front);
        }
    }

    // ---- the picture ----------------------------------------------------------------------------

    /// The land, the sky and the air, behind the keys. Returns the glitch's tear, if there is one, for the screen to apply.
    pub fn draw_scene(&mut self, sink: &mut dyn Sink) -> Option<Tear> {
        self.wear();
        let colors = Colors::of(self.world.theme.dark);
        let opaque = self.world.theme.opaque;
        self.scape.hush(self.has_candidates || self.bar_items, !opaque, self.bar_label);
        if opaque {
            // The safe picture: one plain sheet, and a rule for the cats to stand on.
            let (w, h) = (self.scape.width(), self.scape.height());
            sink.rect(0.0, 0.0, w, h + self.scape.layout().tail, colors.paper);
            sink.rect(0.0, 0.0, w, 1.0, colors.ink); // one ruled line, and nothing crosses it
            self.scape.prepare(&self.world);
            let feet = self.scape.ridge_at(self.world.cat_x(CatId::Momo) + 20.0) + 2.0;
            sink.rect(0.0, feet, w, 2.0, colors.ink);
            return None;
        }
        self.scape.draw(&self.world, &self.pools, sink, colors);
        self.scape.tear(&self.world)
    }

    /// The sun or moon of the picture, for the keyboard's type to be cut out of.
    #[must_use]
    pub fn disc(&self) -> Option<DiscInfo> {
        if self.world.theme.opaque {
            None
        } else {
            self.scape.disc(self.world.theme.dark)
        }
    }

    /// The sun or moon as the keyboard's type is cut out of it (legacy `Eclipse`, Android `GlyphCanvasSink` DiscCut):
    /// only a whole, lit disc (formed, out of the fog, not the Earth, not a crescent), and only above `horizon`, the
    /// highest land in its columns, where nothing of the land stands in front of it.
    #[must_use]
    pub fn eclipse(&self) -> Option<Eclipse> {
        let d = self.disc()?;
        let spec = self.scape.disc_spec()?;
        if d.earth || spec.crescent || self.scape.formed() < 1.0 || self.world.fog < 1.0 || d.r <= 0.0 {
            return None;
        }
        let horizon = self
            .scape
            .layers()
            .iter()
            .filter(|l| l.spec.kind != LayerKind::Stems && l.n > 0 && l.sub > 0.0)
            .flat_map(|l| {
                let at = |x: f64| ((x / l.sub).floor() as i64).clamp(0, l.n as i64 - 1) as usize;
                l.ridge[at(d.x - d.r)..=at(d.x + d.r)].iter().map(|&v| f64::from(v))
            })
            .fold(f64::INFINITY, f64::min);
        Some(Eclipse { x: d.x, y: d.y, r: d.r, horizon: horizon.min(self.scape.height()) })
    }

    /// What stands in front of the keys.
    pub fn front(&mut self) -> FrontFrame {
        self.wear();
        let scape = &self.scape;
        let mut out = self.world.front(scape.rows_framing(), &|x| scape.ridge_at(x), scape.sky_offset(), scape.scene_name(), self.show_cats, scape.formed());
        // The name of the place keeps off the bar while there are candidates on it.
        if self.has_candidates && out.banner_alpha > 0.0 {
            out.banner_alpha = 0.0;
        }
        out
    }

    /// Everything is where it was left: used before a first frame.
    pub fn prime(&mut self, ticks: u32) {
        for _ in 0..ticks {
            self.step();
        }
    }
}
