//! The poses that jump and never tween (`docs/mew/MDL1.md` §3.9): a layer of a key that stands elsewhere, or shows,
//! during one span of its press, and a layer that shows by how often a word was picked.

use super::pose::PoseOut;

/// From when a [`StepPose`] counts its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Phase {
    /// Since the touch, while the finger is down.
    Down = 0,
    /// Since the finger left.
    Up = 1,
    /// Since the key was struck again before it was back at rest, or repeated while held.
    Again = 2,
}

impl Phase {
    pub const NAMES: [&'static str; 3] = ["down", "up", "again"];

    pub fn from_u8(v: u8) -> Option<Self> {
        [Self::Down, Self::Up, Self::Again].get(usize::from(v)).copied()
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::NAMES.iter().position(|n| *n == name).and_then(|i| Self::from_u8(i as u8))
    }
}

/// One layer of key `key`: moved by `shift` and at `alpha.1` from `at.0` to `at.1` ms of `phase`, in place and at
/// `alpha.0` at any other time. `at.1` = [`StepPose::ON`]: for as long as the phase lasts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepPose {
    pub key: u16,
    pub phase: Phase,
    pub at: (f32, f32),
    pub shift: (f32, f32),
    pub alpha: (f32, f32),
}

impl StepPose {
    pub(super) const FLOATS: usize = 6;
    pub const ON: f32 = 1e6;

    pub(super) fn floats(&self) -> [f32; Self::FLOATS] {
        [self.at.0, self.at.1, self.shift.0, self.shift.1, self.alpha.0, self.alpha.1]
    }

    /// `age`: ms into its phase, `None` when the key is not in it.
    pub(super) fn out(&self, age: Option<f32>) -> PoseOut {
        let within = age.is_some_and(|t| self.at.0 <= t && t < self.at.1);
        if within {
            PoseOut { m: [1.0, 0.0, 0.0, 1.0, self.shift.0, self.shift.1], alpha: self.alpha.1.clamp(0.0, 1.0) }
        } else {
            PoseOut { alpha: self.alpha.0.clamp(0.0, 1.0), ..PoseOut::REST }
        }
    }

    /// How long until it jumps.
    pub(super) fn due(&self, age: Option<f32>) -> f32 {
        let Some(t) = age else { return f32::INFINITY };
        [self.at.0, self.at.1].into_iter().filter(|&at| t < at && at < Self::ON).map(|at| at - t).fold(f32::INFINITY, f32::min)
    }
}

/// Shows while bit `((picks + add) / div) % turn` of `mask` is set and the last pick was `since.0..since.1` ms ago
/// (`since.1` = [`StepPose::ON`]: however long ago, and also before the first).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CountPose {
    pub add: u16,
    pub div: u16,
    pub turn: u16,
    pub mask: u32,
    pub since: (f32, f32),
}

impl CountPose {
    pub(super) fn parse(p: &[u8]) -> Option<Self> {
        let b: &[u8; 20] = p.try_into().ok()?;
        let u = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let f = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let c = Self { add: u(0), div: u(2), turn: u(4), mask: u32::from_le_bytes([b[8], b[9], b[10], b[11]]), since: (f(12), f(16)) };
        let ok = c.div > 0 && (1..=32).contains(&c.turn) && u(6) == 0 && [c.since.0, c.since.1].iter().all(|v| (0.0..=StepPose::ON).contains(v));
        ok.then_some(c)
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(20);
        [self.add, self.div, self.turn, 0].iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b.extend_from_slice(&self.mask.to_le_bytes());
        [self.since.0, self.since.1].iter().for_each(|v| b.extend_from_slice(&v.to_le_bytes()));
        b
    }

    fn always(&self) -> bool {
        self.since == (0.0, StepPose::ON)
    }

    fn counts(&self, picks: u32) -> bool {
        self.mask >> (picks.wrapping_add(u32::from(self.add)) / u32::from(self.div) % u32::from(self.turn)) & 1 != 0
    }

    /// `ago`: ms since the last pick, `None` before the first.
    pub(super) fn out(&self, picks: u32, ago: Option<f32>) -> PoseOut {
        let now = self.always() || ago.is_some_and(|t| self.since.0 <= t && t < self.since.1);
        PoseOut { alpha: f32::from(u8::from(now && self.counts(picks))), ..PoseOut::REST }
    }

    pub(super) fn due(&self, picks: u32, ago: Option<f32>) -> f32 {
        match ago {
            Some(t) if !self.always() && self.counts(picks) => {
                [self.since.0, self.since.1].into_iter().filter(|&at| t < at && at < StepPose::ON).map(|at| at - t).fold(f32::INFINITY, f32::min)
            }
            _ => f32::INFINITY,
        }
    }

    /// The same layer as it is before any pick, for good.
    pub(super) fn still(self) -> Self {
        let shown = self.always() && self.counts(0);
        Self { add: 0, div: 1, turn: 1, mask: u32::from(shown), since: (0.0, StepPose::ON) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_jumps_at_its_two_times_and_is_at_rest_otherwise() {
        let s = StepPose { key: 3, phase: Phase::Up, at: (40.0, 90.0), shift: (0.0, -2.0), alpha: (0.0, 1.0) };
        for (age, shown) in [(None, 0.0), (Some(39.0), 0.0), (Some(40.0), 1.0), (Some(89.0), 1.0), (Some(90.0), 0.0)] {
            let out = s.out(age);
            assert_eq!((out.alpha, out.m[5]), (shown, -2.0 * shown), "{age:?}");
        }
        assert_eq!([s.due(Some(0.0)), s.due(Some(40.0)), s.due(Some(90.0)), s.due(None)], [40.0, 50.0, f32::INFINITY, f32::INFINITY]);
        let held = StepPose { at: (0.0, StepPose::ON), ..s };
        assert_eq!(held.due(Some(5.0)), f32::INFINITY, "nothing is drawn while a key is held");
    }

    #[test]
    fn a_count_shows_its_digits_and_survives_its_bytes() {
        // The tens of a count that starts at 8.
        let tens = |d: u32| CountPose { add: 8, div: 10, turn: 10, mask: 1 << d, since: (0.0, StepPose::ON) };
        for picks in 0..120 {
            let shown: Vec<u32> = (0..10).filter(|&d| tens(d).out(picks, None).alpha > 0.0).collect();
            assert_eq!(shown, [(picks + 8) / 10 % 10]);
        }
        let flash = CountPose { add: 0, div: 1, turn: 1, mask: 1, since: (0.0, 600.0) };
        assert_eq!([None, Some(0.0), Some(599.0), Some(600.0)].map(|ago| flash.out(1, ago).alpha), [0.0, 1.0, 1.0, 0.0]);
        assert_eq!((flash.due(1, Some(100.0)), flash.due(1, None)), (500.0, f32::INFINITY));
        assert_eq!(CountPose::parse(&flash.encode()), Some(flash));
        assert_eq!(CountPose::parse(&CountPose { div: 0, ..flash }.encode()), None);
        assert_eq!(flash.still().out(1, Some(0.0)).alpha, 0.0);
    }
}
