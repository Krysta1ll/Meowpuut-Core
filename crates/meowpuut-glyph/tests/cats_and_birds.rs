//! The cats answer the keys as the original did (iOS 1.3.0 / 1.4.2, GLYPH-DEPTH.md): only a picked candidate makes them
//! glad, a backspace only turns 米米莫's face (no step, no run, no change of pose), she keeps her row while typing, and a
//! still picture keeps them still. The candidates' birds are iOS's pixel birds, and the wind races when the typing is fast.

mod support;

use meowpuut_glyph::glyphs::GlyphTable;
use meowpuut_glyph::scenes::ALL;
use meowpuut_glyph::spectacle::{BirdCell, BirdDraw, BirdPose, Moment, Spectacle, FLY, LAND, PERCHED_BIRD, SETTLE};
use meowpuut_glyph::world::{CatId, CatState};
use meowpuut_glyph::{Colors, DisplayList, DrawOp, Engine, Key, Layout, Pools, Theme, World};

fn world(level: i32) -> World {
    World::new(Theme::new(false, level))
}

fn tick(w: &mut World) {
    let layout = Layout::none();
    w.step(&layout, false, true, &|_| 150.0);
}

fn states(w: &World) -> [CatState; 2] {
    CatId::ALL.map(|c| w.cat_state(c))
}

// ---- what makes them glad ------------------------------------------------------------------------------------

#[test]
fn a_space_committed_on_its_own_is_not_a_reason_to_hop() {
    let mut w = world(2);
    w.committed(" ", 1, false, true, false, 0, 0.0, 10.0);
    for s in states(&w) {
        assert!(!s.hop, "{s:?}");
        assert_ne!(s.face, "happy");
    }
    assert_eq!(w.distance, 8, "the journey still counts it");
    w.committed("你", 1, false, true, true, 0, 0.0, 10.0);
    assert!(states(&w).iter().all(|s| s.hop && s.face == "happy"), "a picked candidate: they hop, glad");
}

#[test]
fn the_secret_word_still_answers_unpicked() {
    let mut w = world(2);
    w.committed("喵", 1, false, true, false, 0, 0.0, 10.0);
    assert!(states(&w).iter().all(|s| s.hop && s.face == "meow"));
}

// ---- backspace -----------------------------------------------------------------------------------------------

/// Steps `with` (which had a backspace) and `without` side by side: the poses are the same at every tick.
fn same_poses(mut with: World, mut without: World, ticks: usize) {
    for t in 0..ticks {
        let (a, b) = (states(&with), states(&without));
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.pose, y.pose, "tick {t}: a backspace changed a pose");
            assert!(!x.hop, "tick {t}: a backspace is not a hop");
        }
        if t < 6 {
            assert_eq!(a[1].face, "left", "tick {t}: 米米莫 glances aside");
        }
        tick(&mut with);
        tick(&mut without);
    }
}

#[test]
fn a_backspace_while_typing_leaves_the_cats_at_their_stride() {
    for deep in [false, true] {
        let mut w = world(2);
        w.theme.deep = deep;
        w.letter("a", None);
        tick(&mut w);
        w.land(); // the host's timer brings the foot down
        tick(&mut w);
        let before = w.clone();
        w.backspace(None);
        same_poses(w, before, 30);
    }
}

#[test]
fn a_backspace_after_a_rest_wakes_nobody() {
    let mut w = world(2);
    w.letter("a", None);
    for _ in 0..(12 * 10) {
        tick(&mut w);
    }
    let rest = states(&w);
    assert!(rest.iter().any(|s| s.pose == "loaf" || s.pose == "back"), "{rest:?}");
    let before = w.clone();
    w.backspace(None);
    same_poses(w, before, 12);
}

#[test]
fn the_cats_run_on_fast_steps_never_on_a_held_backspace() {
    let engine = || {
        let mut e = Engine::new(Pools::default());
        e.configure(false, 2, false, false, false);
        e.set_layout(&support::shipped());
        e.force(Some(0));
        e.prime(3);
        e
    };
    let mut e = engine();
    for n in 0..24 {
        e.key(Key::Delete, 100.0, 200.0, false, "");
        e.step();
        let f = e.front();
        assert!(f.dust.is_empty(), "key {n}: no dust behind a backspace");
        assert!(f.cats.iter().all(|c| c.hop_y == 0), "key {n}: no bounding");
    }
    let mut e = engine();
    let mut dust = 0;
    for _ in 0..24 {
        e.key(Key::Letter, 100.0, 200.0, false, "a");
        e.step();
        dust += e.front().dust.len();
    }
    assert!(dust > 0, "letters at the same pace still make them run");
}

#[test]
fn typing_keeps_mimi_on_her_row() {
    let mut e = Engine::new(Pools::default());
    e.set_deep(true);
    e.configure(false, 2, false, false, false);
    e.set_layout(&support::shipped());
    e.force(Some(0));
    e.prime(3);
    e.draw_scene(&mut DisplayList::new()); // the picture is laid out: the rows are known
    assert!(e.scape.rows_framing(), "the place frames the rows");
    e.world.pos = 180.0;
    e.world.target = 180;
    e.step();
    let lane = |e: &Engine| e.world.lanes.map(|l| l[1]).expect("lanes");
    let mut n = 0;
    while !(lane(&e).lane == 1 && (lane(&e).y.unwrap() - lane(&e).to).abs() <= 0.5 && e.world.idle_seconds() >= 2.0) {
        e.step();
        n += 1;
        assert!(n < 12 * 5, "she never went down to row 1");
    }
    for key in [Key::Space, Key::Delete, Key::Letter, Key::Delete] {
        e.key(key, 100.0, 200.0, false, "a");
        for _ in 0..4 {
            e.step();
            assert_eq!(lane(&e).lane, 1, "{key:?}: she stays on her row while typing");
        }
    }
    for _ in 0..(12 * 6) {
        e.step();
    }
    assert_eq!(lane(&e).lane, 0, "left alone five seconds, she goes back up");
}

// ---- a still picture ----------------------------------------------------------------------------------------

#[test]
fn a_still_picture_keeps_the_cats_still() {
    for (level, still) in [(0, false), (2, true)] {
        let mut w = World::new(Theme { still, ..Theme::new(false, level) });
        w.backspace(None);
        w.plain(None, false);
        w.plain(None, true);
        w.committed("你", 1, false, true, true, 0, 0.0, 10.0);
        w.committed("喵", 1, false, true, false, 0, 0.0, 10.0);
        w.cheer(CatId::Mimi);
        for s in states(&w) {
            assert_eq!((s.pose, s.face, s.hop), ("sit", "neutral", false), "level {level} still {still}");
        }
    }
    let mut w = world(2);
    w.backspace(None);
    assert_eq!(w.cat_state(CatId::Mimi).face, "left", "with a clock she still glances aside");
}

// ---- the language key, the tear -------------------------------------------------------------------------------

#[test]
fn the_language_key_makes_one_cat_hop() {
    for (who, other) in [(CatId::Mimi, CatId::Momo), (CatId::Momo, CatId::Mimi)] {
        let mut w = world(2);
        w.cheer(who);
        assert!(w.cat_state(who).hop && w.cat_state(who).face == "happy");
        assert!(!w.cat_state(other).hop);
    }
}

#[test]
fn a_tear_turns_their_heads_not_their_poses() {
    let mut w = world(2);
    w.letter("a", None);
    tick(&mut w);
    let before = states(&w);
    w.committed("bug", 3, false, true, false, 0, 0.0, 10.0); // a secret word: the picture tears
    assert!(w.tick < w.glitch);
    let torn = states(&w);
    for (a, b) in torn.iter().zip(&before) {
        assert_eq!(a.pose, b.pose);
        assert_eq!(a.face, "dizzy");
    }
}

#[test]
fn a_run_of_backspaces_tears_the_picture_in_bands() {
    let mut e = Engine::new(Pools::default());
    e.configure(false, 2, false, false, false);
    e.set_layout(&support::shipped());
    e.force(Some(0));
    e.prime(3);
    for _ in 0..8 {
        e.key(Key::Delete, 100.0, 200.0, false, "");
        e.step();
    }
    let mut d = DisplayList::new();
    let tear = e.draw_scene(&mut d).expect("eight backspaces in a row tear the picture");
    assert_eq!(tear.bands.len(), 4);
    assert!(tear.bands.iter().all(|&(_, h, _)| h >= 4) && tear.negative_h >= 6);
}

// ---- the birds on the candidates ------------------------------------------------------------------------------

fn at(tick: i32) -> Moment {
    Moment { on: true, tick }
}

fn birds(s: &Spectacle, tick: i32) -> Vec<BirdDraw> {
    let mut out = Vec::new();
    s.birds(at(tick), |b| out.push(b));
    out
}

const EDGES: [f64; 8] = [10.0, 50.0, 60.0, 100.0, 110.0, 150.0, 160.0, 200.0];
const TOP: f64 = 41.0;

#[test]
fn birds_glide_down_onto_the_first_and_third_words_and_sit_in_their_middle() {
    let mut s = Spectacle::default();
    s.candidates(at(100), 7, &EDGES, TOP);
    assert!(birds(&s, 100).is_empty() && birds(&s, 101).is_empty(), "a moment before they come");
    for t in 102..100 + SETTLE {
        let b = birds(&s, t);
        assert_eq!(b.len(), 2, "tick {t}");
        assert!(b.iter().all(|b| b.pose != BirdPose::Sitting && b.y < TOP - 6.0), "tick {t}: gliding down {b:?}");
    }
    assert_eq!(100 + SETTLE - 102, LAND);
    let sat = birds(&s, 100 + SETTLE);
    assert_eq!(sat.len(), 2);
    for (b, (l, r, facing)) in sat.iter().zip([(10.0, 50.0, 1), (110.0, 150.0, -1)]) {
        assert_eq!(b.pose, BirdPose::Sitting);
        assert_eq!(b.facing, facing);
        assert!(b.x >= l + (r - l) * 0.25 - 1.0 && b.x <= l + (r - l) * 0.65 + 1.0, "{b:?} on {l}..{r}");
    }
    assert_eq!(birds(&s, 100 + SETTLE + 50), sat, "sitting, they keep still");
    assert!(!s.busy(at(100 + SETTLE + 1)), "nothing to draw again while they sit");
}

#[test]
fn with_two_words_or_one_the_birds_take_those() {
    let mut s = Spectacle::default();
    s.candidates(at(0), 1, &EDGES[..4], TOP);
    assert_eq!(birds(&s, SETTLE).len(), 2);
    s.candidates(at(SETTLE + 1), 2, &EDGES[..2], TOP);
    assert_eq!(birds(&s, 2 * SETTLE + 1).iter().filter(|b| b.pose == BirdPose::Sitting).count(), 1);
}

#[test]
fn new_words_startle_the_sitting_birds_away_left_and_right() {
    let mut s = Spectacle::default();
    s.candidates(at(0), 1, &EDGES, TOP);
    let sat = birds(&s, SETTLE);
    s.candidates(at(SETTLE + 5), 2, &[], TOP); // the bar goes idle
    let t0 = SETTLE + 5;
    let mut last = sat.clone();
    for f in 0..=FLY {
        let now = birds(&s, t0 + f);
        assert!(now.iter().all(|b| b.pose != BirdPose::Sitting), "f {f}: none sits on an empty bar");
        if f > 3 && now.len() == 2 {
            assert!(now[0].x < last[0].x && now[1].x > last[1].x, "f {f}: the first away left, the second right");
            assert!(now.iter().all(|b| b.y < TOP - 6.0));
        }
        last = now;
    }
    assert!(birds(&s, t0 + FLY + 1).is_empty(), "gone");
}

#[test]
fn startled_mid_glide_they_just_go_to_the_new_words() {
    let mut s = Spectacle::default();
    s.candidates(at(0), 1, &EDGES, TOP);
    s.candidates(at(4), 2, &EDGES[4..], TOP);
    assert!(birds(&s, 5).is_empty(), "no flight from words they never reached");
    assert!(birds(&s, 4 + SETTLE).iter().all(|b| b.pose == BirdPose::Sitting && b.x >= 110.0));
}

#[test]
fn no_birds_in_a_still_picture() {
    let mut s = Spectacle::default();
    s.candidates(Moment { on: false, tick: 0 }, 1, &EDGES, TOP);
    assert!(birds(&s, SETTLE).is_empty());
    let mut s = Spectacle::default();
    s.candidates(at(0), 1, &EDGES, TOP);
    s.birds(Moment { on: false, tick: SETTLE }, |b| panic!("drawn when still: {b:?}"));
}

#[test]
fn a_sitting_bird_is_the_ios_pixel_bird_on_the_two_point_grid() {
    let b = BirdDraw { x: 37.0, y: TOP, pose: BirdPose::Sitting, facing: 1, unit: 2.0 };
    let (mut ink, mut paper, mut lowest) = (0, 0, f64::MIN);
    b.cells(|x, y, u, what| {
        assert_eq!(u, 2.0);
        assert!(x % 2.0 == 0.0 && y % 2.0 == 0.0, "({x}, {y}) off the grid: the dots would not pack");
        match what {
            BirdCell::Ink => {
                ink += 1;
                lowest = lowest.max(y + u);
            }
            BirdCell::Paper => paper += 1,
        }
    });
    let x_count = PERCHED_BIRD.iter().map(|r| r.matches('X').count()).sum::<usize>();
    assert_eq!(ink, x_count);
    assert!(paper > x_count / 2, "a margin of paper round it, and the eye");
    assert!(lowest <= TOP, "its feet stand on the type, never in it ({lowest} > {TOP})");
    assert!(lowest >= TOP - 2.0, "and not above it");
    let (mut right, mut left) = (Vec::new(), Vec::new());
    b.cells(|x, y, _, w| right.push((x, y, w)));
    BirdDraw { facing: -1, ..b }.cells(|x, y, _, w| left.push((x, y, w)));
    assert_ne!(right, left, "the second faces the other way");
}

/// The 2 × 2 ink blocks of the birds in a drawn picture (nothing else in 字景 is a 2-point block of plain ink there).
fn bird_ink(e: &mut Engine, top: f64) -> usize {
    let mut d = DisplayList::new();
    e.draw_scene(&mut d);
    let ink = Colors::of(e.world.theme.dark).ink;
    d.ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Rect { y, w, h, color, .. } if *w == 2.0 && *h == 2.0 && *color == ink && *y >= top - 14.0 && *y < top))
        .count()
}

#[test]
fn birds_sit_on_the_candidates_in_every_place_but_the_rare_ones() {
    let x_count = PERCHED_BIRD.iter().map(|r| r.matches('X').count()).sum::<usize>();
    for (i, scene) in ALL.iter().enumerate() {
        let mut e = Engine::new(Pools::default());
        e.configure(false, 2, false, false, false);
        e.set_layout(&support::shipped());
        e.force(Some(i));
        e.prime(3);
        let before = bird_ink(&mut e, TOP);
        e.candidates(1, &EDGES, TOP);
        for _ in 0..SETTLE {
            e.step();
        }
        let after = bird_ink(&mut e, TOP);
        if scene.rare > 0.0 {
            assert_eq!(after, before, "{}: a rare place has no birds", scene.name);
        } else {
            assert!(after >= before + 2 * x_count, "{}: two birds sit ({before} → {after})", scene.name);
        }
    }
}

// ---- the wind ---------------------------------------------------------------------------------------------

#[test]
fn fast_typing_sends_the_wind_across_the_sky() {
    let table = GlyphTable::builtin();
    assert!(table.get('ー').is_some() && table.get('〜').is_some(), "the wind's glyphs are in the type");
    let mut s = Spectacle::default();
    let mut n = 0;
    s.wind(at(5), 393.0, 40.0, |_, _, _| n += 1);
    assert_eq!(n, 0, "no wind when nobody types");
    s.hold(Some("run"));
    s.step(at(5), 0.0, 20.0, 393.0);
    let mut lines = Vec::new();
    s.wind(at(5), 393.0, 40.0, |ch, x, y| lines.push((ch, x, y)));
    assert!(lines.len() >= 40, "{}", lines.len());
    assert!(lines.iter().any(|l| l.0 == '〜'));
    assert!(lines.iter().all(|&(_, x, y)| (4.0..=46.0).contains(&y) && (-60.0..=393.0 + 40.0).contains(&x)));

    // Through the engine: a burst of letters puts the waves into the picture; slow typing does not.
    let waves = |every: u32| {
        let mut e = Engine::new(Pools::default());
        e.configure(false, 2, false, false, false);
        e.set_layout(&support::shipped());
        e.force(Some(0));
        e.prime(3);
        let mut seen = 0;
        for t in 0..36 {
            if t % every == 0 {
                e.key(Key::Letter, 100.0, 200.0, false, "a");
            }
            e.step();
            let mut d = DisplayList::new();
            e.draw_scene(&mut d);
            seen += d.texts().filter(|t| t.0 == '〜').count();
        }
        seen
    };
    assert!(waves(1) > 0, "typing fast stirs the wind");
    assert_eq!(waves(6), 0, "two keys a second leave the sky calm");
}
