//! Two puppets in one list (`MDL1.md` §3.9): each keeps its own moments, its own blinks and its own sleep.

use meowpuut_script::drawlist::pose::{Clip, Moment, Replay, Rule, Track, RIG_CHANNELS};
use meowpuut_script::drawlist::{validate, BudgetCfg, Encoder, PartPose, Pose, PoseOut, Rig, RigOn, Scene, SceneEvent};

const NONE: u8 = PartPose::NONE;

/// Lies flat until a key is touched, then stands up by `by`; `asleep` ms after the last touch it lies down again.
/// Where `blinks`, its state changes now and then while it lies.
fn rig(by: f32, asleep: f32, blinks: bool) -> Rig {
    let mut at = [0.0; RIG_CHANNELS];
    at[0] = by;
    let rule = Rule { on: RigOn::Key, when: NONE, to: 1, clip: NONE, alt: NONE, times: 0, a: 0.0, b: 0.0, p: 1.0 };
    let mut rules = vec![rule, Rule { on: RigOn::Quiet, when: 1, to: 0, a: asleep, ..rule }];
    if blinks {
        rules.push(Rule { on: RigOn::Every, when: 0, to: NONE, clip: 0, alt: 0, a: 500.0, b: 4000.0, ..rule });
    }
    let blink = Clip { ms: 200, replay: Replay::default(), tracks: vec![Track { channel: 1, keys: vec![(0, 5.0), (200, 5.0)] }] };
    Rig { shift_ms: 100.0, moments: vec![Moment::default(), Moment { at, ..Moment::default() }], clips: vec![blink], rules, ..Rig::default() }
}

fn scene(rigs: [Rig; 2]) -> Scene {
    let mut enc = Encoder::new(400.0, 300.0, BudgetCfg::KEYBOARD_THEME);
    for r in &rigs {
        assert!(enc.rig(r));
    }
    for rig in 0..2 {
        enc.push();
        assert!(enc.pose(&Pose::Part(PartPose { rise: 0, swell: 1, rise_by: 1.0, swell_by: 1.0, ..PartPose::new(rig, (0.0, 1.0)) })));
        enc.pop();
    }
    let list = enc.finish();
    validate(&list, list.len(), u16::MAX).expect("two puppets are allowed");
    let mut s = Scene::default();
    s.load(&list, 0.0);
    s
}

#[test]
fn each_puppet_goes_its_own_way_and_both_fall_still() {
    let mut s = scene([rig(1.0, 1000.0, false), rig(3.0, 5000.0, false)]);
    let mut out: Vec<PoseOut> = Vec::new();
    let up = |out: &[PoseOut]| (-out[0].m[5], -out[1].m[5]);
    assert_eq!(s.frame(0.0, &mut out), None, "nothing to do before a key");
    s.tell(SceneEvent::Down { key: 0, x: 0.0 }, 0.0);
    s.tell(SceneEvent::Up { key: 0 }, 10.0);
    s.frame(900.0, &mut out);
    assert_eq!(up(&out), (1.0, 3.0));
    s.frame(1001.0, &mut out);
    s.frame(2500.0, &mut out);
    assert_eq!(up(&out), (0.0, 3.0), "the first one lies down alone");
    s.frame(5200.0, &mut out);
    assert_eq!(s.frame(9000.0, &mut out), None, "both lie: no frame until something is told");
    assert_eq!(up(&out), (0.0, 0.0));
}

#[test]
fn the_same_rules_do_not_blink_together() {
    let mut s = scene([rig(1.0, 1000.0, true), rig(1.0, 1000.0, true)]);
    let mut out = Vec::new();
    let (mut apart, mut blinks) = (0, [0, 0]);
    for t in 0..2000 {
        s.frame(f64::from(t) * 16.0, &mut out);
        let shut = [out[0].m[3] != 1.0, out[1].m[3] != 1.0];
        apart += usize::from(shut[0] != shut[1]);
        (0..2).for_each(|i| blinks[i] += usize::from(shut[i]));
    }
    assert!(blinks.iter().all(|&n| n > 40), "{blinks:?}");
    assert!(apart * 2 > blinks[0] + blinks[1], "{apart} of {blinks:?}");
}
