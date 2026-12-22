//! What a scene follows besides keys (`MDL1.md` §3.9).

use meowpuut_script::drawlist::pose::{ChangePose, Replay, Clip, Driver, Moment, Rule, Spring, Track};
use meowpuut_script::drawlist::{validate, BudgetCfg, Encoder, KnotPose, LayerPose, PartPose, Pose, PoseOut, Rig, RigOn, Scene, SceneEvent, StrandPose};

const NONE: u8 = PartPose::NONE;
const KEY: Rule = Rule { on: RigOn::Key, when: NONE, to: NONE, clip: NONE, alt: NONE, times: 0, a: 0.0, b: 0.0, p: 1.0 };

fn list(draw: impl FnOnce(&mut Encoder)) -> Vec<u8> {
    let mut enc = Encoder::new(400.0, 300.0, BudgetCfg::KEYBOARD_THEME);
    draw(&mut enc);
    let list = enc.finish();
    validate(&list, list.len(), u16::MAX).expect("the list is valid");
    list
}

fn bar(words: bool) -> Vec<u8> {
    list(|enc| {
        enc.push();
        let pose = LayerPose { alpha: (0.0, 1.0), shift: (0.0, -40.0), enter: 200.0, leave: 200.0, ..LayerPose::new(u16::from(words), Driver::Typing, (0.0, 0.0)) };
        assert!(enc.pose(&Pose::Layer(pose)));
        enc.pop();
    })
}

#[test]
fn a_layer_goes_over_when_the_bar_fills_and_turns_back_where_it_is() {
    let (mut s, mut out) = (Scene::default(), Vec::<PoseOut>::new());
    s.load(&bar(false), 0.0);
    assert_eq!(s.frame(0.0, &mut out), None, "what is there from the start does not move");
    assert_eq!((out[0].alpha, out[0].m[5]), (0.0, 0.0));
    s.load(&bar(true), 1000.0);
    assert_eq!(s.frame(1050.0, &mut out), Some(0.0));
    let cut = out[0].alpha;
    assert!((0.4..0.7).contains(&cut), "{cut}");
    // Another word list is no change; an empty bar is one.
    s.load(&bar(true), 1050.0);
    s.load(&bar(false), 1050.0);
    s.frame(1050.0, &mut out);
    assert!((out[0].alpha - cut).abs() < 1e-3, "{} {cut}", out[0].alpha);
    assert_eq!(s.frame(1300.0, &mut out), None);
    assert_eq!(out[0].alpha, 0.0);
}

#[test]
fn a_push_swings_the_same_at_every_frame_rate_and_comes_to_rest() {
    let push = Clip { ms: 20, replay: Replay::Late, tracks: vec![Track { channel: 2, keys: vec![(0, -60.0)] }] };
    let rig = Rig {
        shift_ms: 100.0,
        moments: vec![Moment::default()],
        clips: vec![push],
        rules: vec![Rule { clip: 0, ..KEY }],
        springs: vec![Spring { channel: 2, k: 62.0, c: 4.6 }],
        ..Rig::default()
    };
    let list = list(|enc| {
        assert!(enc.rig(&rig));
        enc.push();
        assert!(enc.pose(&Pose::Part(PartPose { slide: (2, 1.0), ..PartPose::new(0, (0.0, 0.0)) })));
        enc.pop();
    });
    let run = |step: f64, taps: u32| {
        let (mut s, mut out) = (Scene::default(), Vec::<PoseOut>::new());
        s.load(&list, 0.0);
        (0..taps).for_each(|_| s.tell(SceneEvent::Down { key: 0, x: 0.0 }, 0.0));
        let (mut t, mut at) = (0.0, 0.0);
        while t < 240.0 {
            t += step;
            s.frame(t, &mut out);
            at = out[0].m[4];
        }
        while s.frame(t, &mut out).is_some() {
            t += step;
            assert!(t < 5000.0, "it never rests");
        }
        assert_eq!(out[0], PoseOut::REST, "rest is rest");
        at
    };
    let slow = run(40.0, 1);
    assert!(slow < -3.0, "{slow}");
    assert!((slow - run(8.0, 1)).abs() < 0.01);
    assert_eq!(run(8.0, 1), run(8.0, 5), "quick taps do not add up");
}

#[test]
fn two_drawings_of_one_body_change_places_at_one_moment() {
    let mut lying = Moment::default();
    lying.at[8] = 1.0;
    let rig = Rig { shift_ms: 1000.0, moments: vec![Moment::default(), lying], rules: vec![Rule { to: 1, a: 300.0, ..KEY }], ..Rig::default() };
    let list = list(|enc| {
        assert!(enc.rig(&rig));
        for (from, until) in [(-1.0, 0.5), (0.5, 2.0)] {
            enc.push();
            assert!(enc.pose(&Pose::Part(PartPose { within: (8, from, until), ..PartPose::new(0, (0.0, 0.0)) })));
            enc.pop();
        }
    });
    let (mut s, mut out) = (Scene::default(), Vec::<PoseOut>::new());
    s.load(&list, 0.0);
    s.tell(SceneEvent::Down { key: 0, x: 0.0 }, 0.0);
    let mut seen = Vec::new();
    for t in 0..=40 {
        s.frame(f64::from(t) * 10.0, &mut out);
        assert_eq!(out[0].alpha + out[1].alpha, 1.0, "one of the two at any time");
        seen.push(out[1].alpha);
    }
    assert_eq!((seen[14], seen[16]), (0.0, 1.0), "half way through the rule's own 300 ms");
    assert!(seen.windows(2).filter(|w| w[0] != w[1]).count() == 1);
    assert_eq!(s.frame(1000.0, &mut out), None);
}

const PIECES: u8 = 18;

/// A rope of 60 pt from a ball at (100, 20), which a key pushes up by 30 pt/s, to a paw at (130, 40) inside a scope of
/// half size; channel 1 of the puppet is the pull. All of it `down` pt lower.
fn tied(pull: (u8, u8), down: f32) -> Vec<u8> {
    tied_as(pull, down, StrandPose::WEIGHT, StrandPose::SWING)
}

fn tied_as(pull: (u8, u8), down: f32, weight: f32, swing: f32) -> Vec<u8> {
    let push = Clip { ms: 20, replay: Replay::Late, tracks: vec![Track { channel: 0, keys: vec![(0, 90.0)] }] };
    let mut tight = Moment::default();
    tight.at[1] = 1.0;
    let rig = Rig {
        shift_ms: 100.0,
        moments: vec![Moment::default(), tight],
        clips: vec![push],
        rules: vec![Rule { clip: 0, ..KEY }, Rule { on: RigOn::Pick, to: 1, ..KEY }],
        springs: vec![Spring { channel: 0, k: 62.0, c: 4.6 }],
        ..Rig::default()
    };
    let knot = |enc: &mut Encoder, end: u8, at: (f32, f32)| {
        assert!(enc.push() && enc.pose(&Pose::Knot(KnotPose { rope: 0, end, at })) && enc.pop());
    };
    list(|enc| {
        assert!(enc.rig(&rig));
        for piece in 0..PIECES {
            assert!(enc.push() && enc.pose(&Pose::Strand(StrandPose { rope: 0, piece, of: PIECES, slack: 60.0, floor: 70.0 + down, weight, swing, pull })) && enc.pop());
        }
        assert!(enc.push() && enc.pose(&Pose::Part(PartPose { rise: 0, rise_by: 1.0, ..PartPose::new(0, (0.0, 0.0)) })));
        knot(enc, 0, (100.0, 20.0 + down));
        assert!(enc.pop() && enc.push() && enc.translate(30.0, 0.0) && enc.scale(0.5, 0.5));
        knot(enc, 1, (200.0, 80.0 + down * 2.0));
        enc.pop();
    })
}

fn ends(out: &[PoseOut]) -> [(f32, f32); 2] {
    let last = &out[usize::from(PIECES) - 1].m;
    [(out[0].m[4], out[0].m[5]), (last[4] + last[0], last[5] + last[1])]
}

/// The lowest point of the rope and its length.
fn shape(out: &[PoseOut]) -> (f32, f32) {
    let pieces = &out[..usize::from(PIECES)];
    (pieces.iter().fold(0.0, |m, p| m.max(p.m[5])), pieces.iter().map(|p| p.m[0].hypot(p.m[1])).sum())
}

fn settle(s: &mut Scene, out: &mut Vec<PoseOut>, mut t: f64) -> f64 {
    let from = t;
    while s.frame(t, out) == Some(0.0) {
        t += 16.0;
        assert!(t - from < 6000.0, "it never rests");
    }
    t
}

#[test]
fn a_rope_hangs_follows_its_knots_and_then_lies_still() {
    let (mut s, mut out) = (Scene::default(), Vec::<PoseOut>::new());
    let list = tied((NONE, 0), 0.0);
    s.load(&list, 0.0);
    assert_eq!(s.frame(0.0, &mut out), None, "it is there at rest, with nothing to play");
    assert_eq!(ends(&out).map(|p| (p.0.round(), p.1.round())), [(100.0, 20.0), (130.0, 40.0)], "through the scope the paw is in");
    let (low, long) = shape(&out);
    assert!((45.0..70.0).contains(&low) && (58.0..62.0).contains(&long), "{low} {long}");
    let rest = out.clone();
    s.tell(SceneEvent::Down { key: 0, x: 0.0 }, 1000.0);
    s.tell(SceneEvent::Up { key: 0 }, 1001.0);
    s.frame(1016.0, &mut out);
    assert_eq!(s.frame(1120.0, &mut out), Some(0.0));
    let up = ends(&out);
    assert!(up[0].1 < 15.0 && (up[1].1 - 40.0).abs() < 0.01, "{up:?}");
    // A new word list in the middle of the swing.
    s.load(&list, 1120.0);
    assert_eq!(ends(&{ s.frame(1120.0, &mut out); out.clone() }), up);
    let t = settle(&mut s, &mut out, 1136.0);
    assert!(out.iter().zip(&rest).all(|(a, b)| a.m.iter().zip(b.m).all(|(a, b)| (a - b).abs() < 1.5)), "back where it hung");
    let still = out.clone();
    s.frame(t + 60_000.0, &mut out);
    assert_eq!(out, still, "still is still");
}

#[test]
fn a_rope_goes_along_when_a_new_list_is_laid_out_elsewhere() {
    let (mut s, mut out) = (Scene::default(), Vec::<PoseOut>::new());
    s.load(&tied((NONE, 0), 0.0), 0.0);
    s.frame(0.0, &mut out);
    let before = shape(&out).0;
    for (n, down) in [12.0, 0.0].into_iter().enumerate() {
        s.load(&tied((NONE, 0), down), 1000.0 * (n + 1) as f64);
        for i in 0..20 {
            s.frame(1000.0 * (n + 1) as f64 + f64::from(i) * 16.0, &mut out);
            assert!((shape(&out).0 - before - down).abs() < 0.5, "it swings: {before} + {down}, frame {i}: {}", shape(&out).0);
        }
    }
}

#[test]
fn a_skin_says_how_heavy_a_rope_is_and_how_long_it_swings() {
    // How far the middle of it goes in all after a push, and how low it hangs at rest.
    let sways = |weight: f32, swing: f32| {
        let (mut s, mut out) = (Scene::default(), Vec::<PoseOut>::new());
        s.load(&tied_as((NONE, 0), 0.0, weight, swing), 0.0);
        assert_eq!(s.frame(0.0, &mut out), None, "it starts at rest");
        let low = shape(&out).0;
        s.tell(SceneEvent::Down { key: 0, x: 0.0 }, 1000.0);
        s.tell(SceneEvent::Up { key: 0 }, 1001.0);
        let (mut way, mut at) = (0.0, (out[9].m[4], out[9].m[5]));
        for i in 1..300 {
            s.frame(1000.0 + f64::from(i) * 16.0, &mut out);
            let to = (out[9].m[4], out[9].m[5]);
            way += (to.0 - at.0).hypot(to.1 - at.1);
            at = to;
        }
        (way, low)
    };
    let ribbon = sways(StrandPose::WEIGHT, StrandPose::SWING);
    let (stiff, lively) = (sways(StrandPose::WEIGHT, 10.0), sways(StrandPose::WEIGHT, 2000.0));
    assert!(stiff.0 < ribbon.0 && ribbon.0 < lively.0 && (lively.1 - ribbon.1).abs() < 1.0, "{ribbon:?} {lively:?}");
    let floating = sways(0.0, StrandPose::SWING);
    assert!(floating.1 < ribbon.1 - 2.0, "{ribbon:?} {floating:?}");
}

#[test]
fn a_rope_pulls_tight_when_its_puppet_says_so() {
    let (mut s, mut out) = (Scene::default(), Vec::<PoseOut>::new());
    s.load(&tied((0, 1), 0.0), 0.0);
    s.tell(SceneEvent::Pick, 0.0);
    settle(&mut s, &mut out, 16.0);
    let (low, long) = shape(&out);
    let span = 30.0f32.hypot(20.0);
    assert!(low < 41.0 && (long - span).abs() < 0.5, "{low} {long} {span}");
}

#[test]
fn a_picture_has_its_words_in_place() {
    let words = list(|enc| {
        enc.push();
        assert!(enc.pose(&Pose::Change(ChangePose { slot: 0, hash: 1, centre: (0.0, 0.0), w: 0.0, ms: 120.0, stretch: 0.0, squash: 0.0, alpha_from: 0.0, laid: (1.0, 0.0) })));
        enc.pop();
    });
    let (mut s, mut out) = (Scene::default(), Vec::<PoseOut>::new());
    s.load(&words, 0.0);
    s.frame(0.0, &mut out);
    assert_eq!(out[0].alpha, 0.0, "words come in");
    s.tell(SceneEvent::Rest, 0.0);
    assert_eq!(s.frame(0.0, &mut out), None);
    assert_eq!(out[0].alpha, 1.0);
}
