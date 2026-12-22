//! What paper does in a list (`MDL1.md` §3.9): it comes up at the finger's end, turns over, and its scraps pile up.

use meowpuut_script::drawlist::sensitive::strip_hit_following;
use meowpuut_script::drawlist::{validate, BudgetCfg, Driver, Encoder, ImageFit, ImageSampling, KeyFeel, KeyPose, LayerPose, OpIter, Pose, PilePose, PoseOut, Scene, SceneEvent, OP_IMAGE, OP_IMAGE_DEF};

fn list(poses: &[Pose]) -> Vec<u8> {
    let mut enc = Encoder::new(400.0, 300.0, BudgetCfg::KEYBOARD_THEME);
    for p in poses {
        enc.push();
        assert!(enc.pose(p));
        enc.pop();
    }
    let list = enc.finish();
    validate(&list, list.len(), u16::MAX).expect("valid");
    list
}

fn at(list: &[u8], x: f32, now: f64) -> Vec<PoseOut> {
    let (mut s, mut out) = (Scene::default(), Vec::new());
    s.load(list, 0.0);
    s.tell(SceneEvent::Down { key: 0, x }, 0.0);
    s.frame(now, &mut out);
    out
}

fn y_of(p: &PoseOut, (x, y): (f32, f32)) -> f32 {
    p.m[1] * x + p.m[3] * y + p.m[5]
}

const KEY: Pose = Pose::Key(KeyPose { key: 0, rect: [100.0, 200.0, 200.0, 40.0], feel: KeyFeel {
    attack: 95.0, fall: 60.0, wave: 1e6, latch: 0.0, hold: 420.0, push: (0.0, 0.0), swell: 0.0, reach: 40.0, falloff: 34.0, margin: 12.0,
    hold_gain: 1.0, lean: 0.0, finger: 0.0, pulse: 0.0, pulse_ms: 90.0, squash: 0.0,
} });

fn layer(l: LayerPose) -> Pose {
    Pose::Layer(LayerPose { delay: 0.0, enter: 95.0, leave: 190.0, ..l })
}

#[test]
fn the_fingers_end_comes_up() {
    let l = list(&[KEY, layer(LayerPose { turn: (0.0, 0.03), hinge: (100.0, 300.0), ..LayerPose::new(0, Driver::Lift, (200.0, 220.0)) })]);
    let ends = |x: f32| {
        let p = at(&l, x, 200.0)[1];
        (y_of(&p, (100.0, 220.0)) - 220.0, y_of(&p, (300.0, 220.0)) - 220.0)
    };
    let (left, right) = ends(120.0);
    assert!(left < -5.0 && right.abs() < 0.01, "{left} {right}");
    let (left, right) = ends(280.0);
    assert!(right < -5.0 && left.abs() < 0.01, "{left} {right}");
}

#[test]
fn one_side_shows_at_a_time_as_it_turns_over() {
    let side = |flip: f32| layer(LayerPose { flip, ..LayerPose::new(0, Driver::Lift, (200.0, 220.0)) });
    let l = list(&[KEY, side(1.0), side(-1.0)]);
    let seen = |t: f64| at(&l, 200.0, t)[1..].iter().map(|p| p.alpha).collect::<Vec<_>>();
    assert_eq!((seen(0.0), seen(200.0)), (vec![1.0, 0.0], vec![0.0, 1.0]));
    assert!((0..20).all(|i| seen(f64::from(i) * 7.0).iter().sum::<f32>() <= 1.0));
}

#[test]
fn scraps_pile_up_and_are_swept_away() {
    let scrap = |nth: u8| Pose::Pile(PilePose { nth, pivot: (50.0, 290.0), shift: (0.0, -16.0), turn: (1.1, 0.2), delay: 60.0, enter: 260.0 });
    let l = list(&[scrap(1), scrap(2), scrap(5)]);
    let (mut s, mut out) = (Scene::default(), Vec::new());
    s.load(&l, 0.0);
    let mut shown = |s: &mut Scene, t: f64| {
        let wait = s.frame(t, &mut out);
        (out.iter().map(|p| p.alpha > 0.0).collect::<Vec<_>>(), wait)
    };
    assert_eq!(shown(&mut s, 0.0), (vec![false; 3], None));
    s.tell(SceneEvent::Pick, 0.0);
    assert_eq!(shown(&mut s, 100.0), (vec![true, false, false], Some(0.0)));
    assert_eq!(shown(&mut s, 400.0), (vec![true, false, false], None), "it lies, and nothing is drawn again");
    (0..9).for_each(|i| s.tell(SceneEvent::Pick, 500.0 + f64::from(i)));
    assert_eq!(shown(&mut s, 900.0), (vec![true; 3], None));
    // A password field shows none, and counts none that could show afterwards.
    let mut quiet = l.clone();
    strip_hit_following(&mut quiet).expect("a list");
    s.load(&quiet, 1000.0);
    assert_eq!(shown(&mut s, 1000.0).0, vec![false; 3]);
    s.tell(SceneEvent::NewLine, 1100.0);
    s.tell(SceneEvent::Pick, 1200.0);
    s.load(&l, 2000.0);
    assert_eq!(shown(&mut s, 2000.0), (vec![false; 3], None));
}

#[test]
fn a_password_field_shows_nothing_of_the_finger() {
    let l = LayerPose::new(0, Driver::Lift, (200.0, 220.0));
    let mut quiet = list(&[
        KEY,
        layer(LayerPose { turn: (0.0, 0.03), hinge: (100.0, 300.0), ..l }),
        layer(LayerPose { flip: 1.0, ..l }),
        layer(LayerPose { flip: -1.0, ..l }),
    ]);
    strip_hit_following(&mut quiet).expect("a list");
    validate(&quiet, quiet.len(), u16::MAX).expect("still a list");
    for x in [120.0, 280.0] {
        assert_eq!(at(&quiet, x, 200.0), at(&quiet, x, 0.0));
    }
}

#[test]
fn views_that_use_one_picture_declare_it_once() {
    let mut key = Encoder::new(80.0, 40.0, BudgetCfg::KEYBOARD_THEME);
    assert!(key.image_def(1, 8, 8, [7; 32]));
    assert!(key.image(1, ImageFit::Fill, ImageSampling::Linear, 0.0, 0.0, 8.0, 8.0, [0.0, 0.0, 1.0, 1.0], 1.0, 0.0));
    let key = key.finish();
    let mut all = Encoder::new(80.0, 40.0, BudgetCfg::KEYBOARD_THEME);
    for _ in 0..2 {
        all.push();
        assert!(all.pose(&Pose::Pile(PilePose { nth: 1, pivot: (0.0, 0.0), shift: (0.0, 0.0), turn: (0.0, 0.0), delay: 0.0, enter: 100.0 })));
        all.append_list(&key).expect("valid");
        all.pop();
    }
    let all = all.finish();
    validate(&all, all.len(), u16::MAX).expect("one declaration");
    // A scope that shows nothing is skipped whole, so the declaration is in none.
    assert_eq!(OpIter::new_checked(&all, all.len(), u16::MAX).expect("valid").1.next().map(|o| o.opcode), Some(OP_IMAGE_DEF));
    assert_eq!(OpIter::new_checked(&all, all.len(), u16::MAX).expect("valid").1.filter(|o| o.opcode == OP_IMAGE).count(), 2);
}
