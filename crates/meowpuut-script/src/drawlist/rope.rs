//! Ropes of a [`Scene`](super::pose::Scene) (`MDL1.md` §3.9): a line of points between two knots, each knot tied to
//! whatever moves in the list. It hangs, pulls tight, lies down on its floor, and once it lies still it takes no more
//! frames until a knot moves.

use super::pose::{KnotPose, PoseOut, StrandPose};

const LINKS: usize = 10;
/// The longest a step of the clock may be (s); after a longer pause the rope goes on from where it was.
const STEP_MAX: f32 = 0.034;
const STEPS_PER_S: f32 = 120.0;
const TURNS: usize = 8;
/// Still: no point moves further than this in a step (pt), for this many steps on end.
const STILL: f32 = 0.01;
const STILL_STEPS: u8 = 12;
/// A knot this far from where it was did not move: another page was put up (pt).
const JUMP: f32 = 24.0;

/// One link of the way from a scope to the view: a transform of the list, or the `POSE` with that number.
#[derive(Clone, Copy, Debug)]
pub(super) enum Link {
    Fixed([f32; 6]),
    Pose(usize),
}

pub(super) fn mul(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

/// Where the scope behind `way` is now, and how much of it shows.
fn scope(way: &[Link], poses: &[PoseOut]) -> PoseOut {
    way.iter().fold(PoseOut::REST, |at, link| match link {
        Link::Fixed(m) => PoseOut { m: mul(at.m, *m), ..at },
        Link::Pose(i) => PoseOut { m: mul(at.m, poses[*i].m), alpha: at.alpha * poses[*i].alpha },
    })
}

fn apply(m: [f32; 6], (x, y): (f32, f32)) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// The point that `m` takes to `(x, y)`; `None` when `m` is flat.
fn undo(m: [f32; 6], (x, y): (f32, f32)) -> Option<(f32, f32)> {
    let det = m[0] * m[3] - m[1] * m[2];
    let (x, y) = (x - m[4], y - m[5]);
    (det.abs() > 1e-6).then(|| ((m[3] * x - m[2] * y) / det, (m[0] * y - m[1] * x) / det))
}

#[derive(Clone, Copy, Debug, Default)]
struct Point {
    at: (f32, f32),
    was: (f32, f32),
}

#[derive(Clone, Debug)]
pub(super) struct Rope {
    pub strand: StrandPose,
    /// The scope its strand is drawn in. The rope lives in this scope's own lengths, so it shrinks as one with it.
    home: Vec<Link>,
    /// Both ends. A paw drawn in two poses has a knot in each; the one that shows counts.
    knots: Vec<(KnotPose, Vec<Link>)>,
    points: Option<[Point; LINKS]>,
    still: u8,
    pull: f32,
    last: f64,
    /// The last step (s): the speeds in `points` are per step.
    step: f32,
    /// Its list is new: where the knots are now is the list's doing, not a movement.
    fresh: bool,
}

impl Rope {
    /// `before`: the same rope in the last list, which this one goes on from.
    pub fn new(strand: StrandPose, home: &[Link], knots: Vec<(KnotPose, Vec<Link>)>, before: Option<&Rope>, now: f64) -> Self {
        let (points, still, last, step) = before.map_or((None, 0, now, 1.0 / STEPS_PER_S), |b| (b.points, 0, b.last, b.step));
        Self { strand, home: home.to_vec(), knots, points, still, pull: before.map_or(0.0, |b| b.pull), last, step, fresh: true }
    }

    fn end(&self, end: u8, home: [f32; 6], poses: &[PoseOut]) -> Option<(f32, f32)> {
        self.knots.iter().filter(|(k, _)| k.end == end).find_map(|(k, way)| {
            let at = scope(way, poses);
            if at.alpha > 0.0 { undo(home, apply(at.m, k.at)) } else { None }
        })
    }

    /// Moves it on to `now`; `pull` 1 takes all slack out of it. True while it moves.
    pub fn advance(&mut self, now: f64, poses: &[PoseOut], pull: f32) -> bool {
        let dt = ((now - self.last).max(0.0) * 1e-3) as f32;
        self.last = now;
        let home = scope(&self.home, poses).m;
        let (Some(a), Some(b)) = (self.end(0, home, poses), self.end(1, home, poses)) else {
            self.points = None;
            return false;
        };
        if let (true, Some(p)) = (core::mem::take(&mut self.fresh), &mut self.points) {
            let (by_a, by_b) = (away(p[0].at, a), away(p[LINKS - 1].at, b));
            if by_a.0.hypot(by_a.1).max(by_b.0.hypot(by_b.1)) < JUMP {
                for (i, q) in p.iter_mut().enumerate() {
                    let t = i as f32 / (LINKS - 1) as f32;
                    let by = (by_a.0 + (by_b.0 - by_a.0) * t, by_a.1 + (by_b.1 - by_a.1) * t);
                    q.at = (q.at.0 + by.0, q.at.1 + by.1);
                    q.was = (q.was.0 + by.0, q.was.1 + by.1);
                }
            }
        }
        let moved = |p: &[Point; LINKS]| far(p[0].at, a).max(far(p[LINKS - 1].at, b));
        match &self.points {
            Some(p) if moved(p) < JUMP => {
                if moved(p) >= STILL || pull != self.pull {
                    self.still = 0;
                } else if self.still >= STILL_STEPS {
                    return false;
                }
                self.pull = pull;
                let dt = dt.min(STEP_MAX);
                let n = (dt * STEPS_PER_S).round().max(1.0);
                for _ in 0..n as u32 {
                    self.one(a, b, pull, dt / n, self.strand.swing);
                }
            }
            _ => {
                self.points = Some(core::array::from_fn(|i| {
                    let t = i as f32 / (LINKS - 1) as f32;
                    let at = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t + (core::f32::consts::PI * t).sin() * 6.0);
                    Point { at, was: at }
                }));
                (self.still, self.pull) = (0, pull);
                for _ in 0..600 {
                    // However long the skin lets it swing, it starts at rest.
                    self.one(a, b, pull, 1.0 / STEPS_PER_S, self.strand.swing.min(StrandPose::SWING));
                    if self.still >= STILL_STEPS {
                        break;
                    }
                }
                self.still = STILL_STEPS;
            }
        }
        self.still < STILL_STEPS
    }

    fn one(&mut self, a: (f32, f32), b: (f32, f32), pull: f32, dt: f32, swing: f32) {
        let Some(p) = &mut self.points else { return };
        if dt <= 0.0 {
            return;
        }
        let keep = 0.5f32.powf(dt * 1e3 / swing) * dt / self.step;
        self.step = dt;
        let before = p.map(|q| q.at);
        for q in p.iter_mut() {
            let v = ((q.at.0 - q.was.0) * keep, (q.at.1 - q.was.1) * keep);
            q.was = q.at;
            q.at = (q.at.0 + v.0, q.at.1 + v.1 + self.strand.weight * dt * dt);
        }
        let span = far(a, b) * 1.0005;
        let link = (self.strand.slack + (span - self.strand.slack) * pull.clamp(0.0, 1.0)).max(span) / (LINKS - 1) as f32;
        for _ in 0..TURNS {
            (p[0].at, p[LINKS - 1].at) = (a, b);
            for i in 0..LINKS - 1 {
                let (from, to) = (p[i].at, p[i + 1].at);
                let d = far(from, to).max(1e-6);
                let m = (d - link) / d / 2.0;
                let by = ((to.0 - from.0) * m, (to.1 - from.1) * m);
                p[i].at = (from.0 + by.0, from.1 + by.1);
                p[i + 1].at = (to.0 - by.0, to.1 - by.1);
            }
        }
        (p[0].at, p[LINKS - 1].at) = (a, b);
        for q in &mut p[1..LINKS - 1] {
            q.at.1 = q.at.1.min(self.strand.floor);
        }
        let most = p.iter().zip(before).fold(0.0f32, |m, (q, was)| m.max(far(q.at, was)));
        self.still = if most < STILL { self.still.saturating_add(1) } else { 0 };
    }

    /// Takes the line from (0, 0) to (1, 0) onto piece `piece` of `of`; a length across it stays as long as it is.
    pub fn piece(&self, piece: u8, of: u8) -> PoseOut {
        let Some(p) = &self.points else { return PoseOut { alpha: 0.0, ..PoseOut::REST } };
        let (a, b) = (through(p, f32::from(piece) / f32::from(of)), through(p, f32::from(piece + 1) / f32::from(of)));
        let (x, y) = (b.0 - a.0, b.1 - a.1);
        let long = x.hypot(y).max(1e-6);
        PoseOut { m: [x, y, -y / long, x / long, a.0, a.1], alpha: 1.0 }
    }
}

fn away(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    (b.0 - a.0, b.1 - a.1)
}

fn far(a: (f32, f32), b: (f32, f32)) -> f32 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// The smooth line through the points (Catmull-Rom), `t` from 0 to 1.
fn through(p: &[Point; LINKS], t: f32) -> (f32, f32) {
    let u = t * (LINKS - 1) as f32;
    let i = (u as usize).min(LINKS - 2);
    let t = u - i as f32;
    let q = [p[i.saturating_sub(1)].at, p[i].at, p[i + 1].at, p[(i + 2).min(LINKS - 1)].at];
    let on = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
    (on(q[0].0, q[1].0, q[2].0, q[3].0), on(q[0].1, q[1].1, q[2].1, q[3].1))
}
