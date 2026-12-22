//! 字景: the glyph world drawn as the deck, its per-host world store (show, hide, typing events) and the `draw.field`
//! scenes views lower to.

use super::*;

/// 字景's colours as drawn: the engine's paper, ink and vermilion are the palette's deck, key text and
/// accent; every other colour (the places' hues and their mixes) snaps to RGB555, the 16-bit grain the
/// picture is cut in (each channel the nearest multiple of 255/31).
pub(crate) struct SceneInks {
    engine: [u32; 3],
    theme: [u32; 3],
}

impl SceneInks {
    pub(crate) fn of(pal: &TonePalette, dark: bool) -> Self {
        let c = meowpuut_glyph::Colors::of(dark);
        let rgb = |rgba: u32| rgba >> 8;
        Self {
            engine: [c.paper & 0x00FF_FFFF, c.ink & 0x00FF_FFFF, c.red & 0x00FF_FFFF],
            theme: [rgb(pal.deck[0].color), rgb(pal.key_text), rgb(pal.accent)],
        }
    }

    /// Engine ARGB -> `MDL1` RGBA.
    fn rgba(&self, argb: u32) -> u32 {
        let rgb = argb & 0x00FF_FFFF;
        let out = match self.engine.iter().position(|&c| c == rgb) {
            Some(i) => self.theme[i],
            None => [16, 8, 0].iter().fold(0, |acc, &s| {
                let c5 = (f64::from((rgb >> s) & 0xFF) * 31.0 / 255.0).round();
                acc | (((c5 * 255.0 / 31.0).round() as u32) << s)
            }),
        };
        (out << 8) | (argb >> 24)
    }

    /// Engine ARGB -> remapped ARGB for `meowpuut_glyph::Mdl1`.
    fn argb(&self, argb: u32) -> u32 {
        let rgba = self.rgba(argb);
        (rgba >> 8) | (rgba << 24)
    }
}

pub(crate) struct InkedSink<'a> {
    mdl: &'a mut meowpuut_glyph::Mdl1,
    inks: &'a SceneInks,
    /// Device pixels to a point.
    scale: f64,
}

impl meowpuut_glyph::Sink for InkedSink<'_> {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        // A block larger than a dot has its edges on whole device pixels. Two opaque cells meeting at a fractional pixel
        // (a 10 pt cell is 26.25 px at 2.625×) each cover only part of it, and the replayer's antialiasing lets what is
        // under them show through as a hairline grid. Dots (`Mdl1`'s 1 pt / 2 pt / 3 pt cells) are tiled exactly and keep theirs.
        let dot = meowpuut_glyph::Mdl1::is_dot(x, y, w, h);
        let color = self.inks.argb(color);
        if dot {
            self.mdl.rect(x, y, w, h, color);
        } else {
            let snap = |v: f64| (v * self.scale).round() / self.scale;
            let (x0, y0, x1, y1) = (snap(x), snap(y), snap(x + w), snap(y + h));
            self.mdl.rect(x0, y0, x1 - x0, y1 - y0, color);
        }
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16) {
        self.mdl.text(ch, cx, cy, size, mono, self.inks.argb(color), weight);
    }

    fn erase(&mut self, x: f64, y: f64, w: f64, h: f64) {
        self.mdl.erase(x, y, w, h);
    }

    fn layer_end(&mut self) {
        self.mdl.layer_end();
    }
}

/// The bar shows words to pick, not the idle row. The status text (`secondary`) stands only in the idle
/// row (iOS `CandidateRegionView.idle`), and every other item there is a quick mark (，。？！、), so
/// a list holding a status item holds no candidates.
pub(crate) fn has_active_candidates(layout: &LayoutState) -> bool {
    !layout.candidates.is_empty() && !layout.candidates.iter().any(|c| c.secondary)
}

/// 字景 for this layout at the moment the keyboard is called up (the arrival's first frame, as the
/// fixed capture holds it): the land, and what is near (the corner's bank and what passes in front).
/// Also returns what stands in front of the land (the cats: legacy `GlyphFrontView`), resolved from the same world,
/// the glitch's tear and the sun or moon the keyboard's type is cut out of.
pub(crate) fn glyph_picture(tm: &ThemeModel, layout: &LayoutState) -> GlyphPicture {
    use meowpuut_glyph::{Engine, Key, Layout as GLayout, Pools};

    // 字景 is laid on the page's rows, never on one key: a key a layout rule moved, resized or turned (a solved page's
    // keys come in their drawn frames) takes neither its row nor the legend size with it. A row's centre is the
    // commonest centre of its keys that stand upright at z 0 (all of the row's keys when none does).
    let upright = |i: usize| layout.key_turns.get(i).is_none_or(|t| t.angle == 0.0 && t.z == 0);
    let mut row_centers = Vec::new();
    for r in 0..layout.grid_rows {
        let row: Vec<usize> = (0..layout.keys.len()).filter(|&i| layout.keys[i].row == r).collect();
        let standing: Vec<usize> = row.iter().copied().filter(|&i| upright(i)).collect();
        let set = if standing.is_empty() { &row } else { &standing };
        if let Some(c) = crate::layout::commonest(set.iter().map(|&i| layout.keys[i].y + layout.keys[i].h * 0.5)) {
            row_centers.push(c);
        }
    }
    // The solved page's own rows (the mode's base rows, which 字景 is laid on) win over the host's key metrics.
    if let Some(g) = &layout.geometry {
        row_centers = g.row_centers().iter().map(|&c| f64::from(c)).collect();
    }
    if row_centers.is_empty() {
        row_centers = vec![109.5, 163.5, 217.5, 271.5];
    }
    // The visible legend is twice iOS's `legendHalf` (min(10.5, 0.24 of the key height)), on the plain letter key: the
    // commonest character key height (any key's on a page with no character key), as the host grid's `row` unit.
    let chars: Vec<f32> = layout.keys.iter().filter(|k| k.role == KeyRole::Character).map(|k| k.h).collect();
    let key_h = if chars.is_empty() { crate::layout::commonest(layout.keys.iter().map(|k| k.h)) } else { crate::layout::commonest(chars.into_iter()) }.unwrap_or(43.0);
    let legend_half = (key_h * 0.24).min(10.5);
    let mut gl = GLayout::new(
        f64::from(layout.view_w),
        f64::from(layout.view_h),
        &row_centers,
        2.0 * legend_half,
        f64::from(layout.bar_y + layout.bar_h * 0.5),
        f64::from(layout.bar_y),
        f64::from(layout.bar_h),
    );
    gl.inset = f64::from(tm.glyph_seam.0);
    // A place framed on the skyline stands just under the bar's top, as iOS 1.3.0 frames it (the cats' feet above the
    // candidates, which lie over them), never so high that a cat's head leaves the picture; or on the host's own horizon.
    gl.skyline_floor = meowpuut_glyph::world::CatId::ALL.iter().map(|&c| meowpuut_glyph::cats::tall(c) as f64).fold(0.0, f64::max) * gl.cat_unit;
    if layout.glyph_horizon > 0.0 {
        gl.horizon = f64::from(layout.glyph_horizon);
    }
    // iOS GlyphScene frames a rows place on `GlyphLayout.lanes[0]`: the second row's centre, less the legend
    // half and 2.5 pt (the prototype's ridge sits about 6 pt higher on a phone).
    if let Some(r1) = row_centers.get(1) {
        gl.rows_ridge = r1 - legend_half - 2.5;
    }
    let forced = if layout.glyph_scene > 0 { Some((layout.glyph_scene as usize - 1).min(11)) } else { tm.glyph_scene };
    // `effects_tier` 0/1/2 are iOS `.lite`/`.standard`/`.full`, the engine's levels 0/1/2 (3 is never chosen by a host).
    let lv = match layout.effects_tier { 0 => 0, 2 => 2, _ => 1 };
    let configure = |eng: &mut Engine| {
        eng.configure(layout.dark, lv, layout.reduce_motion, layout.opaque || layout.high_contrast, false);
        eng.set_layout(&gl);
        eng.set_candidates(has_active_candidates(layout));
        eng.set_bar_items(!layout.candidates.is_empty());
        eng.set_bar_label(layout.candidates.iter().find(|c| c.secondary).map(|c| (f64::from(c.x), f64::from(c.x + c.w))));
    };
    let fresh = || {
        let mut eng = Engine::new(Pools::default());
        eng.set_deep(tm.glyph_deep);
        configure(&mut eng);
        if let Some(sc) = forced {
            eng.force(Some(sc));
        }
        eng.restore(layout.glyph_distance, true);
        eng.prime(1);
        eng.arrive();
        eng
    };
    // One world per surface, as legacy keeps one per backdrop: a relayout only reframes it (`configure` sets the
    // layout every build). Only what the world is made with tells two surfaces apart.
    let sig = GlyphSig { forced, deep: tm.glyph_deep };
    let mut store = glyph_store();
    store.used += 1;
    let used = store.used;
    let at = match store.sessions.iter().position(|s| s.sig == sig) {
        Some(i) => i,
        None => {
            if store.sessions.len() >= GLYPH_SESSIONS_MAX {
                let oldest = store.sessions.iter().enumerate().min_by_key(|(_, s)| s.used).map_or(0, |(i, _)| i);
                store.sessions.swap_remove(oldest);
            }
            store.sessions.push(GlyphSession::new(sig, fresh(), layout));
            store.sessions.len() - 1
        }
    };
    let events = std::mem::take(&mut store.events);
    let explicit = store.explicit;
    let s = &mut store.sessions[at];
    s.used = used;
    s.built = true;
    configure(&mut s.eng);
    // iOS `GlyphBackdrop.swift:171` `now = Int(elapsed * fps) + 1`, stepped to by `GlyphWorld.advance(to:)`
    // (`GlyphWorld.swift:490-496`): every tick in turn, except that a gap of more than 48 ticks (the clock
    // was held) is crossed in one step, the world's own tick with it. A show (`glyph_show`) may start the host's
    // clock anew: the world goes on from where it was. A clock behind the newest one seen (two host threads) draws
    // the world as it is (iOS `if now <= tick`). The cast saturates and the sums do, for a clock of any size.
    let ticks = (f64::from(layout.clock_ms) * f64::from(meowpuut_glyph::world::FPS) / 1000.0).floor() as i64;
    if s.rebase {
        s.rebase = false;
        s.offset = s.tick.saturating_sub(ticks.saturating_add(1));
        s.clock_ms = layout.clock_ms;
        // What was committed elsewhere while the keyboard was away moves the place on, not the picture. Within a
        // showing the commits arrive as events (kind 5), so the host's distance is not read again until the next show.
        s.eng.caught_up(layout.glyph_distance);
    }
    if layout.clock_ms >= s.clock_ms {
        let now = ticks.saturating_add(1).saturating_add(s.offset);
        if now.saturating_sub(s.tick) > 48 {
            let skip = now - 1 - s.tick;
            s.eng.world.tick = s.eng.world.tick.wrapping_add(i32::try_from(skip).unwrap_or(i32::MAX));
            s.tick = now - 1;
        }
        while s.tick < now {
            s.eng.step();
            s.tick += 1;
        }
        s.clock_ms = layout.clock_ms;
    }
    // The secret words forget what was typed after their pause, on the world's own clock.
    let hm = s.eng.world.clock_hm;
    s.eng.set_clock(hm, s.tick.saturating_mul(1000) / i64::from(meowpuut_glyph::world::FPS));
    // The foot comes down 60–160 ms after a typing key (iOS `GlyphBackdrop.stepNow`, 0.6 of the time since the key before).
    if s.land_at.is_some_and(|t| layout.clock_ms >= t) {
        s.land_at = None;
        s.eng.land();
    }
    // Events reach the world after it has caught up (iOS `GlyphBackdrop.send`). Before a host sends them
    // (`mkd_glyph_event`), a key that newly shows its popup stands in for a letter key.
    let composing = has_active_candidates(layout);
    // In a sensitive field (`LayoutState.sensitive`) no key leaves its place behind: no ring, no place in the world.
    let place = |at: Option<(f64, f64)>| at.filter(|_| !layout.sensitive);
    if layout.sensitive {
        s.ring = None;
    }
    if !explicit && layout.popup_key != s.popup {
        if let Some(k) = layout.popup_key.and_then(|i| layout.keys.get(usize::from(i))) {
            let at = place(Some((f64::from(k.x + k.w * 0.5), f64::from(k.y + k.h * 0.5))));
            // Never the label: a secret field's keys would reach the world through it.
            s.key(glyph_key_of(k), at, composing, "", layout.clock_ms);
        }
    }
    s.popup = layout.popup_key;
    // Every event waiting is applied by this build, whatever the tick: a key shows in the frame its press is built
    // into, as legacy draws its ring and the world's answer at once (`GlyphBackdrop.send`), and the clock is not moved.
    for ev in events {
        match ev {
            GlyphEvent::Key { kind, at, composing } => s.key(kind, place(at), composing, "", layout.clock_ms),
            GlyphEvent::Letter { at, composing, letter } => s.key(Key::Letter, place(at), composing, &letter, layout.clock_ms),
            GlyphEvent::Committed { text, graphemes, japanese, readable, chosen } => s.eng.committed(&text, graphemes, japanese, readable, chosen),
            GlyphEvent::Cheer { cat } => s.eng.cheer(cat),
        }
    }
    // Birds settle on the words to pick; only a new set (or the idle row) is news to them.
    let (sig, top) = perches(tm, layout, &mut s.perch_edges);
    if sig != s.perch_sig {
        s.perch_sig = sig;
        s.eng.candidates(sig, &s.perch_edges, top);
    }
    let eng = &mut s.eng;
    let (mut land, mut near) = (meowpuut_glyph::DisplayList::new(), meowpuut_glyph::DisplayList::new());
    let tear = eng.draw_scene(&mut land);
    let eclipse = eng.eclipse();
    let near_now = eng.near();
    if let Some(n) = &near_now {
        n.draw(&mut near, meowpuut_glyph::Colors::of(layout.dark), false);
    }
    need_clock(meowpuut_glyph::world::FPS as u16);
    // The depth ring runs by the screen between the land and what is near (iOS `GlyphBackdrop.ring` guards: depth,
    // not still, level 2).
    let ring_frame = s.ring.and_then(|(x, y, at)| {
        let frame = ((layout.clock_ms - at) / 50.0).floor();
        (0.0..4.0).contains(&frame).then_some((x, y, frame as usize))
    });
    match (ring_frame, &near_now) {
        (Some((x, y, frame)), Some(n)) if n.level >= 2 && !n.still => {
            draw_glyph_ring(&mut land, x, y, frame, meowpuut_glyph::Colors::of(layout.dark));
            need_clock(GLYPH_RING_CLOCK_HZ);
        }
        (None, _) => s.ring = None,
        _ => {}
    }
    let mut front = meowpuut_glyph::DisplayList::new();
    let at = FrontAt { unit: gl.cat_unit, dark: layout.dark, width: f64::from(layout.view_w), bar_mid: f64::from(layout.bar_y + layout.bar_h * 0.5) };
    draw_glyph_front(&mut front, &eng.front(), near_now.as_ref(), &at);
    store.eclipse = eclipse;
    GlyphPicture { land, near, front, tear, eclipse }
}

/// Where birds may settle on the bar (iOS `CandidateStripUIView.followPicture`, Android `candidateSpan`): the left and
/// right edge of each unchosen word's type (its pixel advance at the bar's size, centred in its cell, never wider than
/// the cell) and the line the tops of the type stand on, with a signature of the set. A bar with nothing to pick is
/// signature 0 and no edges, which startles any bird sitting.
pub(crate) fn perches(tm: &ThemeModel, layout: &LayoutState, edges: &mut Vec<f64>) -> (i32, f64) {
    edges.clear();
    if !has_active_candidates(layout) {
        return (0, 0.0);
    }
    let table = meowpuut_glyph::GlyphTable::builtin();
    let (mut sig, mut top) = (0x811C_9DC5u32, f64::INFINITY);
    for c in layout.candidates.iter().filter(|c| !c.selected && !c.secondary) {
        let size = f64::from((c.h * 0.79).min(20.0) * tm.candidate_scale);
        let w = (meowpuut_glyph::page::text_width(&table, &c.text, 1) * size / 12.0).min(f64::from(c.w));
        let cx = f64::from(c.x + c.w * 0.5);
        edges.extend([cx - w / 2.0, cx + w / 2.0]);
        top = top.min(f64::from(c.y + c.h * 0.5) - size / 2.0);
        for b in c.text.bytes().chain((cx.round() as i32).to_le_bytes()) {
            sig = (sig ^ u32::from(b)).wrapping_mul(16_777_619);
        }
    }
    if edges.is_empty() {
        return (0, 0.0);
    }
    // 0 is the idle row's signature: a set that hashes to it is told apart.
    (i32::from_le_bytes(sig.to_le_bytes()) | i32::from(sig == 0), top)
}

/// What a 字景 world is kept for: one keyboard surface. Two surfaces built in one process (the live keyboard and a
/// preview) each keep their own, as each legacy `GlyphBackdrop` holds its own `GlyphWorld`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct GlyphSig {
    forced: Option<usize>,
    deep: bool,
}

pub(crate) struct GlyphSession {
    sig: GlyphSig,
    eng: meowpuut_glyph::Engine,
    /// The world's tick, in iOS `GlyphWorld.tick` terms (1 at the first frame of a showing).
    tick: i64,
    /// The newest host clock seen since the show began.
    clock_ms: f32,
    /// The world's tick less the host's at the clock the show began with; `rebase` takes it at the next build.
    offset: i64,
    rebase: bool,
    popup: Option<u16>,
    /// The signature of the words the birds were last told of, and their edges (kept, so a build allocates none).
    perch_sig: i32,
    perch_edges: Vec<f64>,
    /// The depth ring running: where the key was and the clock it was pressed at (one at a time, as legacy).
    ring: Option<(f64, f64, f32)>,
    /// When the step in hand comes down, and when the last typing key was.
    land_at: Option<f32>,
    key_ms: Option<f32>,
    used: u64,
    /// Built since the keyboard last went away: the world a showing draws, kept when it goes away again.
    built: bool,
}

impl GlyphSession {
    fn new(sig: GlyphSig, eng: meowpuut_glyph::Engine, layout: &LayoutState) -> Self {
        Self { sig, eng, tick: 1, clock_ms: 0.0, offset: 0, rebase: false, popup: layout.popup_key, perch_sig: 0, perch_edges: Vec::new(), ring: None, land_at: None, key_ms: None, used: 0, built: false }
    }

    /// One key down; `at` is where (`None` when the field keeps it secret), and only a placed key sends out the ring.
    fn key(&mut self, kind: meowpuut_glyph::Key, at: Option<(f64, f64)>, composing: bool, letter: &str, now_ms: f32) {
        use meowpuut_glyph::Key;
        if let Some((x, y)) = at {
            self.ring = Some((x, y, now_ms));
        }
        // iOS `GlyphBackdrop.stepNow` runs for a letter, Space and Return (not Delete or other keys).
        if matches!(kind, Key::Letter | Key::Space | Key::Return) {
            let since = self.key_ms.map_or(f32::INFINITY, |t| now_ms - t);
            self.land_at = Some(now_ms + (since * 0.6).clamp(60.0, 160.0));
            self.key_ms = Some(now_ms);
        }
        self.eng.key_at(kind, at, composing, letter);
    }
}

/// A host's typing, for the 字景 world it is showing (`mkd_glyph_event`). Text is held only until the next build
/// hands it to the world, as legacy `GlyphBackdrop.send` holds it until its queue runs.
pub enum GlyphEvent {
    /// `at`: where on the keyboard, `None` for a secret field's key (its place would tell which key it was).
    Key { kind: meowpuut_glyph::Key, at: Option<(f64, f64)>, composing: bool },
    Letter { at: Option<(f64, f64)>, composing: bool, letter: String },
    Committed { text: String, graphemes: i32, japanese: bool, readable: bool, chosen: bool },
    /// The language key's strip changed the way of typing or the script: that cat hops (iOS 1.4.2 `cheer`).
    Cheer { cat: meowpuut_glyph::world::CatId },
}

impl GlyphEvent {
    /// The only way text enters: an unreadable field's text is dropped here, so the world never holds it.
    #[must_use]
    pub fn committed(text: &str, graphemes: i32, japanese: bool, readable: bool, chosen: bool) -> Self {
        Self::Committed { text: if readable { text.to_owned() } else { String::new() }, graphemes, japanese, readable, chosen }
    }

    #[must_use]
    pub fn letter(x: f64, y: f64, composing: bool, readable: bool, letter: &str) -> Self {
        let (at, letter) = if readable { (Some((x, y)), letter.to_owned()) } else { (None, String::new()) };
        Self::Letter { at, composing, letter }
    }
}

pub(crate) struct GlyphStore {
    sessions: Vec<GlyphSession>,
    events: Vec<GlyphEvent>,
    /// The host sends its own key events, so popups no longer stand in for them.
    explicit: bool,
    /// Between `glyph_hide` and `glyph_show`: events are dropped. `hidden_at` times the arrival's grace.
    hidden: bool,
    hidden_at: Option<std::time::Instant>,
    used: u64,
    /// The sun or moon of the 字景 frame last built, for the host's own type (`mkd_glyph_eclipse`).
    eclipse: Option<meowpuut_glyph::Eclipse>,
}

pub(crate) const GLYPH_SESSIONS_MAX: usize = 4;
/// Bounds what waits for a build: a host that keeps typing while no 字景 frame is being built.
pub(crate) const GLYPH_EVENTS_MAX: usize = 64;

// One store for the process, not per thread: hosts build on whichever thread their queue runs on.
pub(crate) static GLYPH_SESSIONS: std::sync::Mutex<GlyphStore> = std::sync::Mutex::new(GlyphStore { sessions: Vec::new(), events: Vec::new(), explicit: false, hidden: false, hidden_at: None, used: 0, eclipse: None });

/// Legacy `GlyphWorld.formAgain`: a keyboard back within this is the same visit, so the place is not typed anew.
pub(crate) const GLYPH_ARRIVE_AFTER: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) fn glyph_store() -> std::sync::MutexGuard<'static, GlyphStore> {
    GLYPH_SESSIONS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The keyboard went away (`mkd_glyph_hide`, whatever it wore): every world forgets what was typed (iOS
/// `GlyphBackdrop` / Android `GlyphController` on hide), what waits is dropped, and events are refused until the
/// next show. The worlds built since it last went away stay (a few hundred kilobytes each) so the picture goes on
/// where it was; the rest go: a leg of the journey passed, a skin no longer worn, a surface gone. Once hidden, a
/// second hide changes nothing (the host may send one from each way out).
pub fn glyph_hide() {
    let mut store = glyph_store();
    store.events.clear();
    if store.hidden {
        return;
    }
    store.hidden = true;
    store.hidden_at = Some(std::time::Instant::now());
    store.sessions.retain(|s| s.built);
    for s in &mut store.sessions {
        s.built = false;
        s.eng.forget();
        // `forget` lets the birds go with the rest: the next build tells them of the bar anew.
        s.perch_sig = 0;
        s.ring = None;
        s.land_at = None;
        s.key_ms = None;
    }
}

/// The keyboard is shown again (`mkd_glyph_show`): the host's clock may start anew, the worlds go on from where they
/// were, and they arrive again only after a real absence (legacy `appeared(away:)`, 2 s).
pub fn glyph_show() {
    let mut store = glyph_store();
    store.events.clear();
    store.hidden = false;
    let due = store.hidden_at.take().is_none_or(|t| t.elapsed() >= GLYPH_ARRIVE_AFTER);
    for s in &mut store.sessions {
        s.rebase = true;
        if due {
            s.eng.arrive();
        }
    }
}

/// How many 字景 worlds are held (at most four), for hosts' memory probes and tests.
#[must_use]
pub fn glyph_world_count() -> usize {
    glyph_store().sessions.len()
}

/// Lets every 字景 world go (`mkd_glyph_release`: a memory warning, or the keyboard no longer wears 字景).
pub fn glyph_release() {
    let mut store = glyph_store();
    // New vectors, not `clear()`: the emptied capacity (the worlds lie inline) would stay with the process.
    store.sessions = Vec::new();
    store.events = Vec::new();
    store.eclipse = None;
}

/// The sun or moon the 字景 frame last built shows where the host's own type (its candidate bar) is to be cut out of
/// it, or `None` (no 字景 built yet, or a place, moment or setting without a whole, lit disc).
#[must_use]
pub fn glyph_eclipse() -> Option<meowpuut_glyph::Eclipse> {
    glyph_store().eclipse
}

/// Hands one typing event to the 字景 world last built; the next build applies it. A secret field's text never
/// arrives here (the host sends none), and the world keeps no text past its own reactions.
pub fn glyph_event(ev: GlyphEvent) {
    let mut store = glyph_store();
    store.explicit = true;
    if store.hidden || store.sessions.is_empty() {
        return;
    }
    if store.events.len() >= GLYPH_EVENTS_MAX {
        store.events.remove(0);
    }
    store.events.push(ev);
}

/// The wire form of [`GlyphEvent`] (`mkd_glyph_event`): `kind` 0 letter, 1 delete, 2 space, 3 return, 4 other key,
/// 5 committed text, 6 米米莫 cheers, 7 莫莫 cheers (the language key's strip changed the way of typing); `flags` bit 0 composing, bit 1 Japanese, bit 2 a secret field (its text and the key's place are dropped here),
/// bit 3 a candidate was chosen (only then does the word rise). `None` for a kind or flags outside the wire.
#[must_use]
pub fn glyph_event_from_wire(kind: u8, x: f32, y: f32, flags: u8, text: &str, graphemes: u32) -> Option<GlyphEvent> {
    use meowpuut_glyph::Key;
    if flags > 0b1111 {
        return None;
    }
    let (x, y, composing, japanese) = (f64::from(x), f64::from(y), flags & 1 != 0, flags & 2 != 0);
    let (readable, chosen) = (flags & 4 == 0, flags & 8 != 0);
    // A secret field keeps where its keys were as well as what they typed.
    let at = readable.then_some((x, y));
    let key = |kind| Some(GlyphEvent::Key { kind, at, composing });
    match kind {
        0 => Some(GlyphEvent::letter(x, y, composing, readable, text)),
        1 => key(Key::Delete),
        2 => key(Key::Space),
        3 => key(Key::Return),
        4 => key(Key::Other),
        5 => Some(GlyphEvent::committed(text, i32::try_from(graphemes).unwrap_or(i32::MAX), japanese, readable, chosen)),
        6 => Some(GlyphEvent::Cheer { cat: meowpuut_glyph::world::CatId::Mimi }),
        7 => Some(GlyphEvent::Cheer { cat: meowpuut_glyph::world::CatId::Momo }),
        _ => None,
    }
}

/// The engine's kind of key for a key of the layout (Android `KeysView.kt:1736-1740`).
pub(crate) fn glyph_key_of(k: &KeyMetric) -> meowpuut_glyph::Key {
    use meowpuut_glyph::Key;
    if k.role == KeyRole::Space {
        Key::Space
    } else if k.icon_id == 0x83 {
        Key::Delete
    } else if k.icon_id == 0x84 || legends::is_return_title(&k.label) {
        Key::Return
    } else if k.role == KeyRole::Character {
        Key::Letter
    } else {
        Key::Other
    }
}

pub(crate) struct GlyphPicture {
    land: meowpuut_glyph::DisplayList,
    near: meowpuut_glyph::DisplayList,
    front: meowpuut_glyph::DisplayList,
    tear: Option<meowpuut_glyph::scape::Tear>,
    eclipse: Option<meowpuut_glyph::Eclipse>,
}

pub(crate) struct FrontAt {
    /// Points to one pixel of a cat.
    unit: f64,
    dark: bool,
    width: f64,
    bar_mid: f64,
}

/// The front frame as legacy `GlyphFrontView.onDraw` lays it out (Android `GlyphFrontView.kt:56-113`): the fish, then
/// per cat its depth shadow, its stand on a platform, an after-image after a glitch, the cat (only its eyes at night),
/// its z's; what passes near, clipped to each cat (`drawForeLive`); then the dust, the words that rise, the place's name.
pub(crate) fn draw_glyph_front(sink: &mut dyn meowpuut_glyph::Sink, ff: &meowpuut_glyph::world::FrontFrame, near: Option<&meowpuut_glyph::fore::Near>, at: &FrontAt) {
    use meowpuut_glyph::cats::{draw, tall, CatSprite};
    use meowpuut_glyph::noise::{bayer, q, round};
    use meowpuut_glyph::Colors;

    let c = Colors::of(at.dark);
    let k = at.unit / 2.0;
    if let Some((fx, fy)) = ff.fish {
        const FISH: [&str; 3] = ["..XXX..X", ".XXXXXXX", "..XXX..X"];
        let (x0, y0) = (q(f64::from(fx), 3.0), q(f64::from(fy), 3.0));
        for (r, row) in FISH.iter().enumerate() {
            for (col, b) in row.bytes().enumerate() {
                if b == b'X' {
                    sink.rect(x0 + col as f64 * 3.0, y0 + r as f64 * 3.0, 3.0, 3.0, c.ink);
                }
            }
        }
    }
    for d in &ff.cats {
        let (x, feet) = (f64::from(d.x), f64::from(d.feet_y));
        if let (Some(n), false) = (near, d.platform) {
            // With depth the cat stands on its own shadow (at night the dark on the faintly lit ground).
            let tone = if at.dark { c.paper } else { c.ink };
            for b in 0..3 {
                for a in 0..40 {
                    let e = 1.0 - ((f64::from(a) - 20.0) / 20.0).powi(2) - f64::from(b) * 0.22;
                    if bayer(a + d.x, b) < e * 0.85 {
                        sink.rect(f64::from(d.x + a), f64::from(d.feet_y + b), 1.0, 1.0, tone);
                    }
                }
            }
            let len = round(14.0 + 30.0 * n.low_light);
            for b in 0..2 {
                let mut a = 0;
                while a < len - b * 8 {
                    let sx = if n.sun_side > 0 { d.x + 6 - a } else { d.x + 34 + a };
                    if bayer(sx >> 1, b) < (if f64::from(a) < f64::from(len) / 2.0 { 0.5 } else { 0.25 }) {
                        sink.rect(f64::from(sx), f64::from(d.feet_y + b * 2), 2.0, 2.0, tone);
                    }
                    a += 2;
                }
            }
        }
        if d.platform {
            sink.rect(x + 2.0 * k, feet - 1.0, 36.0 * k, 4.0, c.paper);
            sink.rect(x + 4.0 * k, feet, 32.0 * k, 2.0, c.ink);
        }
        let y = feet - tall(d.cat) as f64 * at.unit + f64::from(d.hop_y);
        let sprite = |dx: f64, alpha: f64| CatSprite { cat: d.cat, pose: d.pose, face: d.face, x: x + dx, y, px: at.unit, eyes_only: d.night, suit: d.suit, alpha };
        if let Some(dx) = d.after_image_dx {
            draw(sink, &sprite(f64::from(dx), 0.4), c, at.dark);
        }
        draw(sink, &sprite(0.0, 1.0), c, at.dark);
        if d.zzz {
            for i in 0..3 {
                let zx = x + 36.0 * k + f64::from(i * 11 + (d.z_phase + i) % 2);
                front_label(sink, "ㄗ", zx, feet - 24.0 * k - f64::from(i * 12), 1, c, 1.0);
            }
        }
    }
    if let Some(n) = near {
        // What passes in front of the land passes in front of the cats too, where they stand (`drawForeLive`).
        for d in &ff.cats {
            let (x, feet) = (f64::from(d.x), f64::from(d.feet_y));
            n.draw_passing(&mut RectClip { inner: &mut *sink, x0: x - 4.0, y0: feet - 44.0, x1: x + 44.0, y1: feet + 4.0 }, c);
        }
    }
    for g in &ff.dust {
        sink.text(g.ch, q(g.x, 2.0), q(g.y, 2.0), g.size, false, Colors::with_alpha(c.ink, f64::from(g.alpha)), 400);
    }
    let mut buf = [0u8; 4];
    for m in &ff.motes {
        front_label(sink, m.ch.encode_utf8(&mut buf), q(m.x, 4.0), q(m.y, 4.0), 1, c, f64::from(m.alpha));
    }
    if ff.banner_alpha > 0.0 && !ff.banner_text.is_empty() {
        front_label(sink, &format!("— {} —", ff.banner_text), at.width / 2.0, at.bar_mid, 2, c, f64::from(ff.banner_alpha));
    }
    sink.layer_end();
}

/// Keeps blocks inside a rectangle (Android's `canvas.clipRect` round each cat in `GlyphFrontView.onDraw`). A character
/// is kept whole when its centre is inside.
pub(crate) struct RectClip<'a> {
    inner: &'a mut dyn meowpuut_glyph::Sink,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl meowpuut_glyph::Sink for RectClip<'_> {
    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        let (a, b) = (x.max(self.x0), (x + w).min(self.x1));
        let (c, d) = (y.max(self.y0), (y + h).min(self.y1));
        if a < b && c < d {
            self.inner.rect(a, c, b - a, d - c, color);
        }
    }

    fn text(&mut self, ch: char, cx: f64, cy: f64, size: i32, mono: bool, color: u32, weight: u16) {
        if (self.x0..self.x1).contains(&cx) && (self.y0..self.y1).contains(&cy) {
            self.inner.text(ch, cx, cy, size, mono, color, weight);
        }
    }
}

/// One frame (0..4) of the depth ring a key press runs out from, centred on the key (iOS `GlyphBackdrop.ringFrames`,
/// the reference; GLYPH-DEPTH.md 5d): radii 12, 22, 32, 42, each sparser than the last, in 2 pt cells over a
/// 96 x 70 pt box; a band of ink 4 pt across, solid in the middle and broken at its sides, and outside it a broken
/// rim of paper.
pub(crate) fn draw_glyph_ring(sink: &mut dyn meowpuut_glyph::Sink, x: f64, y: f64, frame: usize, c: meowpuut_glyph::Colors) {
    const RADII: [f64; 4] = [12.0, 22.0, 32.0, 42.0];
    const COVER: [f64; 4] = [1.0, 0.72, 0.46, 0.24];
    const F: f64 = 2.0;
    let (w, h) = (96.0, 70.0);
    let (r, life) = (RADII[frame], COVER[frame]);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (ox, oy) = (x - w / 2.0, y - h / 2.0);
    for j in 0..(h / F) as i32 {
        for i in 0..(w / F) as i32 {
            let d = ((f64::from(i) * F + 1.0 - cx).hypot((f64::from(j) * F + 1.0 - cy) * 1.4) - r).abs();
            if d > 7.0 {
                continue;
            }
            let b = meowpuut_glyph::noise::bayer(i, j);
            let ink = if d <= 2.0 { b < 1.4 * life } else { d <= 4.0 && b < 0.7 * life * (1.0 - (d - 2.0) / 2.0) };
            let rim = !ink && d > 3.0 && d <= 5.0 && b < 0.5 * life;
            if ink || rim {
                sink.rect(ox + f64::from(i) * F, oy + f64::from(j) * F, F, F, if ink { c.ink } else { c.paper });
            }
        }
    }
}

/// A centred run of the built-in pixel type with its round halo (Android `GlyphKeyPainter.label`: the whole line's
/// halo of paper first, then its ink, `scale` points to a pixel), set by the geometry of `meowpuut_glyph::page::say`.
/// A character the built-in type lacks is handed to the sink's own type.
pub(crate) fn front_label(sink: &mut dyn meowpuut_glyph::Sink, text: &str, x: f64, mid: f64, scale: i32, c: meowpuut_glyph::Colors, alpha: f64) {
    use meowpuut_glyph::noise::round;
    use meowpuut_glyph::page::{advance, text_width};
    use meowpuut_glyph::{Colors, GlyphTable};
    use std::collections::BTreeSet;

    let table = GlyphTable::builtin();
    let m = table.metrics;
    let (s, sf) = (i64::from(scale), f64::from(scale));
    let (ink, halo) = (Colors::with_alpha(c.ink, alpha), Colors::with_alpha(c.paper, alpha));
    let w = text_width(&table, text, scale) + 2.0 * sf;
    let gy = i64::from(round(mid));
    let mut cells = BTreeSet::new();
    let mut missing = Vec::new();
    let mut pen = f64::from(round(x - w / 2.0)) + sf;
    for ch in text.chars() {
        let adv = advance(&table, ch);
        if !ch.is_whitespace() {
            let gx = i64::from(round(pen)) + (adv as i64) * s / 2;
            match table.get(ch) {
                Some(g) => {
                    let left = gx - i64::from(g.advance) * s / 2 + i64::from(g.x0) * s;
                    let top = gy - i64::from(m.body_h) * s / 2 + i64::from(m.body_top) * s - i64::from(g.y0) * s;
                    for row in 0..u32::from(g.h) {
                        for col in 0..u32::from(g.w) {
                            if g.bit(col, row) {
                                cells.insert((top + i64::from(row) * s, left + i64::from(col) * s));
                            }
                        }
                    }
                }
                None => missing.push((ch, gx as f64, gy as f64)),
            }
        }
        pen += adv * sf;
    }
    let mut grown = BTreeSet::new();
    for &(y, x) in &cells {
        for a in -3i64..=3 {
            for b in -3i64..=3 {
                if a * a + b * b <= 10 {
                    grown.insert((y + b * s, x + a * s));
                }
            }
        }
    }
    let mut runs = |set: &BTreeSet<(i64, i64)>, color: u32| {
        let mut it = set.iter().peekable();
        while let Some(&(y, x0)) = it.next() {
            let mut x1 = x0 + s;
            while let Some(&&(ny, nx)) = it.peek() {
                if ny != y || nx != x1 {
                    break;
                }
                x1 += s;
                it.next();
            }
            sink.rect(x0 as f64, y as f64, (x1 - x0) as f64, sf, color);
        }
    };
    runs(&grown, halo);
    runs(&cells, ink);
    for (ch, cx, cy) in missing {
        sink.text(ch, cx, cy, 12 * scale, false, ink, 400);
    }
}

/// Emits 字景 under the bar and the keys: the land (torn in a glitch), what is near at night, what stands in front (the
/// fish, the cats, the dust, the words that rise, the place's name) and the bottom seam. The bar's type and the keys'
/// legends with their halos go over all of it, so a legend is always the clearest thing (Android 26A035 `KeyboardView`
/// z 0-4 under the bar and the keys; iOS 1.3.0 `GlyphBackdrop` below them). Returns what is near by day, which goes
/// over the keys with their legends cut out of it, and the sun or moon the legends are cut out of.
pub(crate) fn emit_glyph_world(enc: &mut Encoder, tm: &ThemeModel, pal: &TonePalette, layout: &LayoutState) -> (Vec<meowpuut_glyph::DrawOp>, Option<meowpuut_glyph::Eclipse>) {
    let inks = SceneInks::of(pal, layout.dark);
    let GlyphPicture { land, near, front, tear, eclipse } = glyph_picture(tm, layout);
    emit_glyph_ops(enc, &land.ops, &inks, layout);
    // At night what is near lies on the land under the cats (Android 26A035: near z 3, front z 4).
    let night_near: &[meowpuut_glyph::DrawOp] = if layout.dark { &near.ops } else { &[] };
    emit_glyph_ops(enc, night_near, &inks, layout);
    if let Some(t) = &tear {
        emit_glyph_tear(enc, [&land.ops, night_near], t, &inks, pal.deck[0].color | 0xFF, layout);
    }
    // Before what stands in front: a cat's head over the fade keeps its full strength.
    emit_platter_fade(enc, layout);
    emit_glyph_ops(enc, &front.ops, &inks, layout);
    emit_glyph_seam(enc, tm.glyph_seam.1, layout, layout.view_w);
    (if layout.dark { Vec::new() } else { near.ops }, eclipse)
}

/// The glitch's tear (iOS `GlyphRenderer` 503-528, Android `GlyphController` 708-756): each band of the picture drawn
/// again shifted sideways over paper, and one band turned to its negative. Only the ops that reach into a band are drawn
/// again, so a tear costs about its bands' share of the picture.
pub(crate) fn emit_glyph_tear(enc: &mut Encoder, lists: [&[meowpuut_glyph::DrawOp]; 2], tear: &meowpuut_glyph::scape::Tear, inks: &SceneInks, paper: u32, layout: &LayoutState) {
    use meowpuut_glyph::DrawOp;
    let reaches = |op: &DrawOp, y0: f64, y1: f64| match *op {
        DrawOp::Rect { y, h, .. } | DrawOp::Erase { y, h, .. } => y < y1 && y + h > y0,
        DrawOp::Text { cy, size, .. } => (cy - f64::from(size)) < y1 && (cy + f64::from(size)) > y0,
        DrawOp::LayerEnd => true,
    };
    let w = layout.view_w;
    let mut band = Vec::new();
    for &(y, h, shift) in &tear.bands {
        let (y0, y1) = (f64::from(y), f64::from(y) + f64::from(h));
        band.clear();
        band.extend(lists.iter().flat_map(|l| l.iter()).filter(|op| reaches(op, y0, y1)).cloned());
        if h <= 0 || !enc.push() {
            continue;
        }
        enc.clip(0.0, y as f32, w, h as f32);
        enc.rect(0.0, y as f32, w, h as f32, paper, FillOpts::default());
        enc.translate(shift as f32, 0.0);
        emit_glyph_ops(enc, &band, inks, layout);
        enc.pop();
    }
    if tear.negative_h > 0 && enc.push() {
        let (y, h) = (tear.negative_y as f32, tear.negative_h as f32);
        enc.clip(0.0, y, w, h);
        enc.blend_mode(BlendMode::Difference);
        enc.rect(0.0, y, w, h, WHITE, FillOpts::default());
        enc.pop();
    }
}

/// The system keyboard platter under the extension, sampled from the fixed iOS captures
/// (`kb/parity/ios/glyph/idle-{light,dark}.png`, bottom rows): what iOS shows through the seam.
pub(crate) const HOST_PLATTER_LIGHT: u32 = 0xE3E4_E8FF;
pub(crate) const HOST_PLATTER_DARK: u32 = 0x3636_36FF;

/// The bottom seam over `0..to_x`: 2 pt blocks counted up from the bottom edge show the host's
/// platter where the ordered dither falls below how far up the `drop`-point seam they are (iOS
/// `GlyphLayout.dropBlocks` masks them out, and the opaque system platter shows through).
pub(crate) fn emit_glyph_seam(enc: &mut Encoder, drop: f32, layout: &LayoutState, to_x: f32) {
    let rows = (drop / 2.0) as u8;
    if rows == 0 {
        return;
    }
    let platter = if layout.dark { HOST_PLATTER_DARK } else { HOST_PLATTER_LIGHT };
    let cols = (to_x.min(layout.view_w) / 2.0).ceil() as u32;
    let top = layout.view_h - f32::from(rows) * 2.0;
    for tile in (0..cols).step_by(64) {
        let n = (cols - tile).min(64) as u8;
        let mut bits = vec![0u8; (usize::from(n) * usize::from(rows)).div_ceil(8)];
        for j in 0..rows {
            let by = rows - 1 - j;
            for c in 0..n {
                let bx = tile + u32::from(c);
                if (f32::from(by) + 0.5) * 2.0 / drop < meowpuut_glyph::noise::bayer(bx as i32, i32::from(by)) as f32 {
                    let i = usize::from(j) * usize::from(n) + usize::from(c);
                    bits[i / 8] |= 0x80 >> (i % 8);
                }
            }
        }
        enc.pixel_bits(tile as f32 * 2.0, top, 2.0, platter, 0, n, rows, 0, 0, &bits);
    }
}

/// Emits an engine display list through `meowpuut_glyph::Mdl1` so 1 pt / 2 pt overlapping
/// translucent dots cut cleanly in painting order before tiling into `PIXEL_BITS`.
pub(crate) fn emit_glyph_ops(enc: &mut Encoder, ops: &[meowpuut_glyph::DrawOp], inks: &SceneInks, layout: &LayoutState) {
    use meowpuut_glyph::{DrawOp, Mdl1, Sink};

    if ops.is_empty() {
        return;
    }
    let (view_w, view_h) = (layout.view_w, layout.view_h);
    let mut mdl = Mdl1::new();
    mdl.begin(f64::from(view_w), f64::from(view_h));
    {
        let mut sink = InkedSink { mdl: &mut mdl, inks, scale: f64::from(layout.scale.max(1.0)) };
        for op in ops {
            match *op {
                DrawOp::Rect { x, y, w, h, color } => sink.rect(x, y, w, h, color),
                DrawOp::Text { ch, cx, cy, size, mono, color, weight } => sink.text(ch, cx, cy, size, mono, color, weight),
                DrawOp::Erase { x, y, w, h } => sink.erase(x, y, w, h),
                DrawOp::LayerEnd => sink.layer_end(),
            }
        }
    }
    let sub = mdl.finish().unwrap_or_else(|err| {
        panic!("emit_glyph_ops: Mdl1::finish failed for view {view_w}x{view_h} ({} ops): {err}", ops.len())
    });
    enc.append_list(sub).unwrap_or_else(|err| {
        panic!("emit_glyph_ops: append_list failed for view {view_w}x{view_h} ({} bytes): {err:?}", sub.len())
    });
}

/// `draw.field`'s `cell` (points) at which the glyph engine draws at its own size. In a hero frame any
/// other `cell` scales the whole place by `cell / FIELD_NATIVE_CELL` (larger type, same composition);
/// keyboard frames keep the shipped keyboard picture and ignore it.
pub(crate) const FIELD_NATIVE_CELL: u32 = 6;

/// Shared `draw.field` emitter wired into [`ViewEnv`] for scene views and `keyboard.theme` backdrop views.
pub fn glyph_field_emitter() -> FieldEmitter {
    Arc::new(|call, enc| {
        let base = meowpuut_glyph::field_scene(call.scene).unwrap_or_else(|| {
            panic!("glyph_field_emitter: checked FIELD_SCENE `{}` missing from meowpuut_glyph::field_scene", call.scene)
        });
        let cell = match call.frame {
            FieldFrame::Keyboard => FIELD_NATIVE_CELL,
            FieldFrame::Hero => call.cell,
        };
        let scale = cell as f32 / FIELD_NATIVE_CELL as f32;
        let (w, h) = (f64::from((call.w / scale).max(1.0)), f64::from((call.h / scale).max(1.0)));
        let gl = match call.frame {
            FieldFrame::Keyboard => {
                let rows = [h * 0.25, h * 0.48, h * 0.71, h * 0.90];
                meowpuut_glyph::Layout::new(w, h, &rows, 0.0, 0.0, 0.0, 0.0)
            }
            // The app pages' framing (`meowpuut_glyph::lead::place`): the place fills the box, heights are parts of it.
            FieldFrame::Hero => {
                let mut l = meowpuut_glyph::Layout::new(w, h, &[], 0.0, 0.0, 0.0, 0.0);
                l.wide = true;
                l
            }
        };
        let mut eng = meowpuut_glyph::Engine::new(meowpuut_glyph::Pools::default());
        eng.set_deep(true);
        let lv = match call.passes { 1 => 1, 2 => 2, _ => 3 };
        eng.configure(call.dark, lv, call.reduce_motion, false, false);
        eng.set_layout(&gl);
        eng.force(Some(base.place()));
        eng.arrive();
        let base_ticks = 24u32;
        let anim_ticks = if call.reduce_motion || call.clock_ms <= 0.0 {
            0
        } else {
            (f64::from(call.clock_ms) * f64::from(call.speed.max(0.0)) * f64::from(meowpuut_glyph::world::FPS) / 1000.0).floor() as u32
        };
        if anim_ticks <= 240 {
            eng.prime(base_ticks + anim_ticks);
        } else {
            eng.prime(base_ticks + 8);
            eng.world.tick = eng.world.tick.wrapping_add(anim_ticks as i32 - 8);
            eng.step();
        }
        let (vw, vh) = enc.view_size();
        let mut mdl = meowpuut_glyph::Mdl1::new();
        mdl.begin(f64::from(vw), f64::from(vh));
        let scaled = cell != FIELD_NATIVE_CELL;
        if scaled {
            if !(enc.push() && enc.xform([scale, 0.0, 0.0, scale, call.x, call.y])) {
                return Err(format!("draw.field({}) cell {} transform refused by the budget", call.scene, call.cell));
            }
            let _ = mdl.field(&mut eng, 0.0, 0.0);
        } else {
            let _ = mdl.field(&mut eng, f64::from(call.x), f64::from(call.y));
        }
        let sub = mdl
            .finish()
            .map_err(|err| format!("draw.field({}) Mdl1::finish failed: {err}", call.scene))?;
        enc.append_list(sub)
            .map_err(|err| format!("draw.field({}) append_list failed ({} bytes): {err:?}", call.scene, sub.len()))?;
        if scaled && !enc.pop() {
            return Err(format!("draw.field({}) cell {} transform pop refused", call.scene, call.cell));
        }
        Ok(())
    })
}
