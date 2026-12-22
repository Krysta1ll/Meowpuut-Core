//! `HINT.motion`, derived from what the theme draws (THM.md §5.1; plan C8): `live` when something moves with the
//! clock on its own, `event` (0 Hz at rest, a reaction runs to its horizon and stops) otherwise. The author cannot
//! declare `event`; a `hint { motion: live }` can only add a reason the derivation cannot see.

use meowpuut_script::drawlist::{BudgetCfg, OpIter, OP_ANIM_AMBIENT, OP_LAYER_REGION};

use super::*;

/// Why a theme is `live` (empty: `event`), for the studio's cost view and the tests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Motion {
    pub live: bool,
    pub reasons: Vec<&'static str>,
    /// `HINT.field_clock_hz`: the clock a view with `draw.field` (or 字景) is rebuilt at; 0 = none.
    pub field_clock_hz: u16,
}

/// Derives the motion of a theme from its model and the lists it draws (the static snapshots, which carry every
/// region's `animated` flag and every `ANIM_AMBIENT`).
/// `emitted_clock_hz` is what emitting those lists asked of the host's clock (`built_clock_hz`: 字景's frames).
pub(crate) fn derive(m: &ThemeModel, views_use_clock: bool, emitted_clock_hz: u16, lists: &[&[u8]]) -> Motion {
    let mut out = Motion::default();
    let mut add = |why: &'static str| {
        if !out.reasons.contains(&why) {
            out.reasons.push(why);
        }
    };
    if views_use_clock {
        add("a view with draw.field moves with the clock");
        out.field_clock_hz = VIEW_CLOCK_HZ;
    }
    if emitted_clock_hz > 0 {
        add("字景 or a scene asks the host for a clock");
        out.field_clock_hz = out.field_clock_hz.max(emitted_clock_hz);
    }
    let cfg = BudgetCfg::KEYBOARD_THEME;
    for list in lists {
        let Ok((_, ops)) = OpIter::new_checked(list, cfg.max_bytes, cfg.max_ops) else { continue };
        for op in ops {
            match op.opcode {
                OP_LAYER_REGION if op.payload.get(1) == Some(&1) => add("a damage region is animated (shader, 字景 or scene)"),
                OP_ANIM_AMBIENT => add("an ambient animation runs on the clock"),
                _ => {}
            }
        }
    }
    if m.ops.timelines.iter().any(|t| t.mode == 1) {
        add("a live timeline");
    }
    if m.ops.emitters.iter().any(|e| e.trigger == 0) {
        add("an emitter that is always on");
    }
    if !m.ops.ambients.is_empty() || rigs::rigs_live(m) || scenes::scene_live(m) {
        add("an ambient animation runs on the clock");
    }
    if m.hint.motion == Some(1) {
        add("the theme declares `motion: live`");
    }
    out.live = !out.reasons.is_empty();
    out
}
