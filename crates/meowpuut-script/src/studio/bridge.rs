//! The seam between the studio and the pieces of the engine that are not in
//! this crate or not merged yet (S0 dependencies C4b, C5a/b, C8).
//!
//! `meowpuut-script` knows source; `meowpuut-kdl` knows geometry, draw lists
//! and cost. The kdl crate implements [`StudioHost`] and answers with the
//! data types below; until a dependency lands its method returns
//! [`Pending`] naming the package, and the tests that need the real answer
//! are marked `#[ignore = "pending …"]` with the same name, so the list of
//! what is left is greppable (`rg 'pending S0:'`).

use super::layout_check::{KeyBox, LayoutIssue};

/// A capability waiting for another package.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pending(pub &'static str);

/// One entry of the stack under a point, top first (C3).
#[derive(Clone, Debug)]
pub struct Hit {
    pub part_id: String,
    /// `palette role` of a key, so the studio can scope "all keys like this".
    pub role: Option<String>,
    pub z: u16,
}

/// The arranger's answer: every key's frame and the number of candidates
/// that did not fit (C9).
#[derive(Clone, Debug, Default)]
pub struct Arranged {
    pub keys: Vec<KeyBox>,
    pub dropped_cells: u32,
    /// What the engine's own checker found on this page (E-LAY-002/003/004/005/008, stacked keys).
    pub issues: Vec<LayoutIssue>,
}

/// One line of the cost page (C7), attributable to a part or layer.
#[derive(Clone, Debug)]
pub struct CostLine {
    pub what: String,
    pub part: Option<String>,
    pub used: u64,
    pub limit: u64,
    /// The env corner the value was measured at (`night`, `summer`, …).
    pub corner: Option<String>,
}

impl CostLine {
    pub fn over(&self) -> bool {
        self.used > self.limit
    }
}

/// Lines that exceed their budget, worst ratio first. Over budget is an
/// error to report, never something to degrade silently (C7).
pub fn over_budget(lines: &[CostLine]) -> Vec<&CostLine> {
    let mut over: Vec<&CostLine> = lines.iter().filter(|l| l.over()).collect();
    over.sort_by(|a, b| (b.used * a.limit.max(1)).cmp(&(a.used * b.limit.max(1))));
    over
}

/// What a theme's `FEEL` section says (C13): counts and the cue table. Core validates and counts; the host plays.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeelTable {
    pub sounds: u8,
    pub haptics: u8,
    pub cues: Vec<FeelCue>,
}

/// One `event × key role → sound, haptic` row of `FEEL`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeelCue {
    pub event: u8,
    pub role: u8,
    pub sound: u8,
    pub haptic: u8,
    pub volume: u8,
    pub pitch: u8,
}

/// What `HINT` tells the extension (C10): how often it must redraw when idle, and which env axes it reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewHint {
    /// 0 for `motion event` themes.
    pub idle_hz: u8,
    pub env_axes: u32,
    pub field_clock_hz: u16,
}

/// A typing script step for the test drive (C10): rhythm only, never text.
#[derive(Clone, Copy, Debug)]
pub struct TypeStep {
    pub t_ms: u32,
    /// Palette role index of the key pressed (0 letter, 1 util, 2 space, 3 accent/return).
    pub role: u8,
    pub down: bool,
}

/// The typing signals a theme can read at one moment, derived from a script. This is the simulator's own model
/// (the keyboard measures the same names from real touches): `tap_count` presses so far, `combo` presses in the
/// current run (gaps under 400 ms), `wpm` = presses in the last 10 s ÷ 5 × 6, `energy` = a 300 ms decay of recent
/// presses capped at 1, ages in ms or -1 when it has not happened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Signals {
    pub clock_ms: f32,
    pub tap_count: u32,
    pub combo: u32,
    pub wpm: f32,
    pub energy: f32,
    pub return_age_ms: f32,
    pub space_age_ms: f32,
    /// Since the last press, 250 ms steps, capped at 10 s (`idle_age_ms` of the runtime).
    pub idle_age_ms: f32,
}

/// The signals of `steps` (sorted by time or not) at `t_ms`.
pub fn signals_at(steps: &[TypeStep], t_ms: u32) -> Signals {
    let mut downs: Vec<&TypeStep> = steps.iter().filter(|s| s.down && s.t_ms <= t_ms).collect();
    downs.sort_by_key(|s| s.t_ms);
    let mut combo = 0u32;
    let mut last: Option<u32> = None;
    for s in &downs {
        combo = if last.is_some_and(|l| s.t_ms - l < 400) { combo + 1 } else { 1 };
        last = Some(s.t_ms);
    }
    let recent = downs.iter().filter(|s| t_ms - s.t_ms <= 10_000).count() as f32;
    let energy = downs.iter().map(|s| (-((t_ms - s.t_ms) as f32) / 300.0).exp()).sum::<f32>() / 3.0;
    let age = |role: u8| downs.iter().rev().find(|s| s.role == role).map_or(-1.0, |s| (t_ms - s.t_ms) as f32);
    let idle = last.map_or(10_000.0, |l| (((t_ms - l) / 250) * 250).min(10_000) as f32);
    Signals {
        clock_ms: t_ms as f32,
        tap_count: downs.len() as u32,
        combo,
        wpm: recent / 5.0 * 6.0,
        energy: energy.min(1.0),
        return_age_ms: age(3),
        space_age_ms: age(2),
        idle_age_ms: idle,
    }
}

/// What lives in kdl. Every method has a default so a host may implement
/// only what it has; the rest is [`Pending`].
pub trait StudioHost {
    /// C3: the parts under (x, y) of a `view` wide, top first (`mkd_layout_hit` + MPM1). The same `view` as
    /// [`StudioHost::arrange`], or the point lands on another part.
    fn pick(&self, _src: &str, _view: (f32, f32), _x: f32, _y: f32) -> Result<Vec<Hit>, Pending> {
        Err(Pending("C4b: layout hit with polygons and z"))
    }
    /// C9: the boxes of the keys as the arranger and `place` overrides lay them out.
    fn arrange(&self, _src: &str, _view: (f32, f32)) -> Result<Arranged, Pending> {
        Err(Pending("C4a: deck arrangers and place"))
    }
    /// C7: layered cost with budgets.
    fn cost(&self, _src: &str) -> Result<Vec<CostLine>, Pending> {
        Err(Pending("C7: per-op budgets reported instead of dropped"))
    }
    /// C13: the FEEL table of the theme.
    fn feel(&self, _src: &str) -> Result<FeelTable, Pending> {
        Err(Pending("C8: FEEL/HINT sections"))
    }
    /// C10: what `HINT` says.
    fn hint(&self, _src: &str) -> Result<PreviewHint, Pending> {
        Err(Pending("C8: FEEL/HINT sections"))
    }
    /// C10, C17: the keyboard at `signals`, as RGBA (`w`, `h`, bytes).
    fn preview(&self, _src: &str, _dark: bool, _signals: &Signals, _scale: f32) -> Result<(u32, u32, Vec<u8>), Pending> {
        Err(Pending("C10: preview frames"))
    }
}
