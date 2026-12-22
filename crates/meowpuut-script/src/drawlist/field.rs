//! `FIELD 0x61` (`docs/mew/MDL1.md` §3.9): what a deck shader may know of the page it lies under, and of the fingers on it.
//!
//! The payload holds the keys' frames and the boxes their words stand in, never a word. [`Scene`] turns it into one small
//! picture of distances (a GPU texture on every host), keeps the last presses, and says when nothing of them is left to
//! see. Only a theme's own source reaches this (`LANGUAGE.md` §10.2): an imported theme may not use these inputs.

use super::*;

/// The most keys and word boxes a page may have.
pub const FIELD_BOXES_MAX: usize = 256;
/// The widest the picture may be on a side, in pt: no keyboard is larger.
pub const FIELD_SIDE_MAX: f32 = 2048.0;
/// Presses a shader sees at once.
pub const LIVE_HITS: usize = 8;
/// What a host hands to the shader each frame: the presses, their keys, then `stir`.
pub const LIVE_FLOATS: usize = LIVE_HITS * 8 + 2;

/// How far from a key's frame `keyEdge` still tells the distance, and from a word `wordGap` (pt).
const EDGE_REACH: f32 = 16.0;
const WORD_REACH: f32 = 32.0;
/// Distances are kept in eighths of a point.
const STEP: f32 = 8.0;
const EDGE_ZERO: f32 = 128.0;

/// A press says nothing new after being held this long, and nothing at all this long after its end (`LANGUAGE.md` §8.6).
const HIT_LIVES_MS: f32 = 1000.0;
/// What one touch (down, and up again) adds to `stir`, how fast it goes, and where it counts as still.
const STIR_STEP: f64 = 0.22;
const STIR_FALL_S: f64 = 0.42;
const STIR_STILL: f64 = 0.02;
/// `stir.y` starts over here, long before an `f32` gets coarse.
const STIR_WRAP: f64 = 4096.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FieldKey {
    /// x, y, w, h (pt).
    pub rect: [f32; 4],
    pub radius: f32,
    /// What the key does (`thisKey.name`'s number, `HOSTS.md` §3.1a), never what it says; 0..16.
    pub kind: u8,
}

/// A key with several letters on it, as the nine keys have (`HOSTS.md` §6).
pub const KIND_LETTERS: u8 = 13;

/// A page as a deck shader sees it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Field {
    pub keys: Vec<FieldKey>,
    /// Where words stand: x, y, w, h (pt).
    pub words: Vec<[f32; 4]>,
    /// The shader reads the presses, and `stir`: they keep the keyboard drawing while they change.
    pub hits: bool,
    pub stir: bool,
    /// It reads the clock: every frame is another.
    pub clock: bool,
}

impl Field {
    const HITS: u8 = 1;
    const STIR: u8 = 2;
    const CLOCK: u8 = 4;

    pub fn parse(p: &[u8]) -> Option<Self> {
        let head = p.get(..8)?;
        let count = |at: usize| usize::from(u16::from_le_bytes([head[at], head[at + 1]]));
        let (n_keys, n_words, flags) = (count(0), count(2), head[4]);
        if n_keys > FIELD_BOXES_MAX || n_words > FIELD_BOXES_MAX || flags & !(Self::HITS | Self::STIR | Self::CLOCK) != 0 || head[5..] != [0; 3] {
            return None;
        }
        if p.len() != 8 + n_keys * 24 + n_words * 16 {
            return None;
        }
        let num = |at: usize| Some(f32::from_le_bytes(p.get(at..at + 4)?.try_into().ok()?)).filter(|v| v.abs() <= FIELD_SIDE_MAX);
        let rect = |at: usize| {
            let r = [num(at)?, num(at + 4)?, num(at + 8)?, num(at + 12)?];
            (r[2] >= 0.0 && r[3] >= 0.0).then_some(r)
        };
        let mut out = Self { hits: flags & Self::HITS != 0, stir: flags & Self::STIR != 0, clock: flags & Self::CLOCK != 0, ..Self::default() };
        for i in 0..n_keys {
            let at = 8 + i * 24;
            let (radius, kind) = (num(at + 16)?, p[at + 20]);
            if radius < 0.0 || kind > 15 || p[at + 21..at + 24] != [0; 3] {
                return None;
            }
            out.keys.push(FieldKey { rect: rect(at)?, radius, kind });
        }
        for i in 0..n_words {
            out.words.push(rect(8 + n_keys * 24 + i * 16)?);
        }
        Some(out)
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(8 + self.keys.len() * 24 + self.words.len() * 16);
        b.extend_from_slice(&(self.keys.len() as u16).to_le_bytes());
        b.extend_from_slice(&(self.words.len() as u16).to_le_bytes());
        b.extend_from_slice(&[u8::from(self.hits) * Self::HITS | u8::from(self.stir) * Self::STIR | u8::from(self.clock) * Self::CLOCK, 0, 0, 0]);
        for k in &self.keys {
            k.rect.iter().chain([&k.radius]).for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
            b.extend_from_slice(&[k.kind, 0, 0, 0]);
        }
        self.words.iter().flatten().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b
    }

    /// The picture, top row first, 4 bytes a pt: the distance to the nearest word, the distance to the nearest key's
    /// frame (inside it below zero), that key's kind and number, and 255 (no host may premultiply the rest away).
    fn draw(&self, w: usize, h: usize, out: &mut Vec<u8>) {
        out.clear();
        out.resize(w * h * 4, 255);
        out.chunks_exact_mut(4).for_each(|p| p[2] = 0);
        for &[x, y, bw, bh] in &self.words {
            near(w, h, [x, y, bw, bh], 0.0, WORD_REACH, |at, d| {
                let v = (d.max(0.0) * STEP).round().min(255.0) as u8;
                out[at] = out[at].min(v);
            });
        }
        let mut letters = 0..;
        for (i, k) in self.keys.iter().enumerate() {
            // The nine keys are numbered among themselves: what stands beside them changes as one types.
            let number = if k.kind == KIND_LETTERS { letters.next().unwrap_or(0) } else { i };
            let tag = k.kind << 4 | (number % 16) as u8;
            near(w, h, k.rect, k.radius, EDGE_REACH, |at, d| {
                let v = (d * STEP + EDGE_ZERO).round().clamp(0.0, 255.0) as u8;
                // A key that lies on another has the last word where both are as near.
                if v <= out[at + 1] {
                    (out[at + 1], out[at + 2]) = (v, tag);
                }
            });
        }
    }
}

/// Calls `f` with the byte offset of every pixel within `reach` of a rounded box and its signed distance to the edge.
fn near(w: usize, h: usize, [x, y, bw, bh]: [f32; 4], radius: f32, reach: f32, mut f: impl FnMut(usize, f32)) {
    let (hw, hh) = (bw * 0.5, bh * 0.5);
    let (cx, cy, r) = (x + hw, y + hh, radius.min(hw).min(hh));
    let span = |lo: f32, hi: f32, n: usize| ((lo - reach).floor().max(0.0) as usize, ((hi + reach).ceil().max(0.0) as usize).min(n));
    let ((x0, x1), (y0, y1)) = (span(x, x + bw, w), span(y, y + bh, h));
    for py in y0..y1 {
        let qy = (py as f32 + 0.5 - cy).abs() - hh + r;
        for px in x0..x1 {
            let qx = (px as f32 + 0.5 - cx).abs() - hw + r;
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            if d < reach {
                f((py * w + px) * 4, d);
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Hit {
    /// The key's number on the page it was pressed on.
    key: u16,
    centre: (f32, f32),
    half: (f32, f32),
    kind: u8,
    finger: f32,
    down: f64,
    up: Option<f64>,
}

/// The [`Scene`]'s part a deck shader reads.
#[derive(Default)]
pub(super) struct Live {
    field: Option<Field>,
    bytes: Vec<u8>,
    size: (usize, usize),
    pixels: Vec<u8>,
    revision: u32,
    /// Newest last.
    hits: Vec<Hit>,
    /// `stir` at `stirred`, and what has gathered by then.
    stir: f64,
    flow: f64,
    stirred: f64,
}

impl Live {
    pub(super) fn load(&mut self, payload: Option<&[u8]>, view: (f32, f32), now: f64) {
        let side = |v: f32| v.min(FIELD_SIDE_MAX).ceil() as usize;
        let size = (side(view.0), side(view.1));
        let payload = payload.unwrap_or_default();
        if payload == self.bytes && size == self.size {
            return;
        }
        let before = self.field.take();
        self.bytes = payload.to_vec();
        self.size = size;
        self.field = Field::parse(payload);
        let Some(field) = &self.field else {
            self.hits.clear();
            self.pixels = Vec::new();
            return;
        };
        // Another page has other keys under the same numbers: what a finger is still on there has ended.
        let same = |k: u16| before.as_ref().is_some_and(|b| b.keys.get(usize::from(k)).map(|k| k.rect) == field.keys.get(usize::from(k)).map(|k| k.rect));
        self.hits.iter_mut().filter(|q| q.up.is_none() && !same(q.key)).for_each(|q| q.up = Some(now));
        if !field.hits {
            self.hits.clear();
        }
        if before.is_none_or(|b| b.keys != field.keys || b.words != field.words) || self.pixels.len() != size.0 * size.1 * 4 {
            field.draw(size.0, size.1, &mut self.pixels);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub(super) fn tell(&mut self, event: SceneEvent, now: f64) {
        let Some(field) = &self.field else { return };
        let (hits, stirs) = (field.hits, field.stir);
        let mut touched = false;
        match event {
            SceneEvent::Down { key, x } => {
                let Some(k) = field.keys.get(usize::from(key)) else { return };
                touched = true;
                if hits {
                    if self.hits.len() == LIVE_HITS {
                        self.hits.remove(0);
                    }
                    let half = (k.rect[2] * 0.5, k.rect[3] * 0.5);
                    let centre = (k.rect[0] + half.0, k.rect[1] + half.1);
                    self.hits.push(Hit { key, centre, half, kind: k.kind, finger: x, down: now, up: None });
                }
            }
            SceneEvent::Move { key, x } => self.hits.iter_mut().filter(|q| q.key == key && q.up.is_none()).for_each(|q| q.finger = x),
            SceneEvent::Up { key } => {
                touched = true;
                self.hits.iter_mut().filter(|q| q.key == key && q.up.is_none()).for_each(|q| q.up = Some(now));
            }
            SceneEvent::Cancel => self.hits.iter_mut().filter(|q| q.up.is_none()).for_each(|q| q.up = Some(now)),
            SceneEvent::Delete | SceneEvent::Pick | SceneEvent::NewLine | SceneEvent::Rest => {}
        }
        if touched && stirs {
            (self.stir, self.flow) = self.stir_at(now);
            self.stir = (self.stir + STIR_STEP).min(1.0);
            self.stirred = now;
        }
    }

    /// What is left of the stir, and its integral over time (s).
    fn stir_at(&self, now: f64) -> (f64, f64) {
        let left = self.stir * (-((now - self.stirred).max(0.0) * 0.001) / STIR_FALL_S).exp();
        let left = if left < STIR_STILL { 0.0 } else { left };
        let until = left.max(STIR_STILL.min(self.stir));
        (left, (self.flow + (self.stir - until) * STIR_FALL_S) % STIR_WRAP)
    }

    /// Lets go of what is over; 0 while something of the rest still changes, else infinity.
    pub(super) fn wait(&mut self, now: f64) -> f32 {
        self.hits.retain(|q| q.up.is_none_or(|u| ((now - u) as f32) < HIT_LIVES_MS));
        let moving = self.field.as_ref().is_some_and(|f| f.clock) || self.hits.iter().any(|q| q.up.is_some() || ((now - q.down) as f32) < HIT_LIVES_MS) || self.stir_at(now).0 > 0.0;
        if moving { 0.0 } else { f32::INFINITY }
    }

    pub(super) fn read(&self, now: f64) -> Option<[f32; LIVE_FLOATS]> {
        self.field.as_ref()?;
        let mut out = [0.0; LIVE_FLOATS];
        let (hits, keys) = out[..LIVE_HITS * 8].split_at_mut(LIVE_HITS * 4);
        hits.chunks_exact_mut(4).for_each(|h| h.copy_from_slice(&[-1e4, -1e4, 1e6, 1e6]));
        for ((h, k), q) in hits.chunks_exact_mut(4).zip(keys.chunks_exact_mut(4)).zip(self.hits.iter().rev()) {
            let (held, gone) = match q.up {
                Some(up) => ((up - q.down) as f32, (now - up).max(0.0) as f32),
                None => ((now - q.down).max(0.0) as f32, 0.0),
            };
            let age = held.min(HIT_LIVES_MS) + gone;
            h.copy_from_slice(&[q.centre.0, q.centre.1, age * 0.001, if q.up.is_some() { gone * 0.001 } else { -1.0 }]);
            k.copy_from_slice(&[q.half.0, q.half.1, f32::from(q.kind), q.finger]);
        }
        let (stir, flow) = self.stir_at(now);
        // Its end is below what can be seen: taken off, so that it goes to nothing without a step.
        let seen = ((stir - STIR_STILL) / (1.0 - STIR_STILL)).max(0.0);
        out[LIVE_HITS * 8..].copy_from_slice(&[seen as f32, flow as f32]);
        Some(out)
    }

    pub(super) fn picture(&self) -> Option<(usize, usize, u32, &[u8])> {
        self.field.as_ref().map(|_| (self.size.0, self.size.1, self.revision, self.pixels.as_slice()))
    }
}

/// What [`sensitive::strip_hit_following`] makes of a `FIELD`: the page stays, the presses go.
pub(super) fn hide_hits(p: &mut [u8]) {
    p[4] &= Field::CLOCK;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(field: &Field) -> Vec<u8> {
        let mut e = Encoder::new(100.0, 60.0, BudgetCfg::KEYBOARD_THEME);
        assert!(e.field(field));
        e.finish()
    }

    fn page() -> Field {
        let key = |x: f32, kind| FieldKey { rect: [x, 10.0, 30.0, 40.0], radius: 0.0, kind };
        Field { keys: vec![key(10.0, 0), key(50.0, 6)], words: vec![[20.0, 25.0, 10.0, 10.0]], hits: true, stir: true, clock: false }
    }

    #[test]
    fn the_picture_tells_distances_and_the_nearest_key() {
        let mut s = Scene::default();
        s.load(&list(&page()), 0.0);
        let (w, _, revision, px) = s.picture().expect("a list with a field");
        let at = |x: usize, y: usize| &px[(y * w + x) * 4..][..4];
        assert_eq!(at(25, 30)[0], 0, "on the word");
        assert_eq!(at(39, 30)[0], (9.5 * STEP) as u8);
        assert_eq!(at(10, 30)[1..3], [(EDGE_ZERO - 0.5 * STEP) as u8, 0]);
        assert_eq!(at(49, 30)[1..3], [(EDGE_ZERO + 0.5 * STEP) as u8, 6 << 4 | 1]);
        s.load(&list(&page()), 5.0);
        assert_eq!(s.picture().expect("the same").2, revision);
    }

    #[test]
    fn a_press_moves_the_shader_only_while_something_is_left_of_it() {
        let (mut s, mut poses) = (Scene::default(), Vec::new());
        s.load(&list(&page()), 0.0);
        assert_eq!(s.frame(0.0, &mut poses), None);
        s.tell(SceneEvent::Down { key: 1, x: 60.0 }, 100.0);
        assert_eq!(s.frame(300.0, &mut poses), Some(0.0));
        let live = s.live(300.0).expect("a list with a field");
        assert_eq!(live[..4], [65.0, 30.0, 0.2, -1.0]);
        assert_eq!(live[LIVE_HITS * 4..][..4], [15.0, 20.0, 6.0, 60.0]);
        // Held: it comes to rest; let go: it moves once more, then it is forgotten.
        assert_eq!(s.frame(3000.0, &mut poses), None);
        assert_eq!(s.live(3000.0).expect("held")[2], 1.0);
        s.tell(SceneEvent::Up { key: 1 }, 5000.0);
        assert_eq!(s.frame(5999.0, &mut poses), Some(0.0));
        assert_eq!(s.frame(6200.0, &mut poses), None);
        assert_eq!(s.live(6200.0).expect("over")[2], 1e6);
    }

    #[test]
    fn a_sensitive_field_shows_no_press() {
        let mut bytes = list(&page());
        sensitive::strip_hit_following(&mut bytes).expect("valid");
        let mut s = Scene::default();
        s.load(&bytes, 0.0);
        s.tell(SceneEvent::Down { key: 0, x: 20.0 }, 10.0);
        let live = s.live(20.0).expect("the page is still there");
        assert_eq!((live[2], live[LIVE_HITS * 8]), (1e6, 0.0));
    }
}
