//! 字景's layers as MDL1 draws them: the picture (cats, rising words, the place's name) lies under the bar and the keys;
//! every legend and hint is ink with a halo of paper, never plain type over the land; birds settle on the words to pick
//! and leave with them; a commit within a showing does not move the picture; the idle row is set apart from the land; a
//! glitch tears the land. Its own binary, and its tests one at a time: the 字景 worlds are one store per process.

use std::sync::{Mutex, MutexGuard};

use meowpuut_kdl::builder::{build_keyboard, glyph_eclipse, glyph_event, glyph_event_from_wire, glyph_release, KeyRole, LayoutState, ThemeSource};
use meowpuut_kdl::profile::{capture, composing_bar, idle_bar, layout_from_capture};
use meowpuut_script::drawlist::{OpIter, OP_ANIM_KEY, OP_ANIM_TELEMETRY, OP_BLEND_MODE, OP_GLYPH_RUN, OP_LAYER_REGION, OP_PIXEL_BITS, OP_TEXT};

static STORE: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    STORE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The iPhone capture's keys, 字景 held at `scene` (1-based), at `clock_ms`.
fn phone(scene: u8, clock_ms: f32, dark: bool) -> LayoutState {
    let mut l = layout_from_capture(&capture("iphone-17-pro-max", "idle").expect("idle capture"), dark);
    l.glyph_scene = scene;
    l.clock_ms = clock_ms;
    l.effects_tier = 2;
    l
}

fn build(l: &LayoutState) -> Vec<u8> {
    build_keyboard(ThemeSource::Builtin("glyph"), l).expect("glyph build")
}

/// Builds every tick (12/s) from 0 to `until_ms`, as a host does, the layout `at` gives for each clock.
fn run_to(until_ms: f32, at: impl Fn(f32) -> LayoutState) -> Vec<u8> {
    let mut last = Vec::new();
    for tick in 0u32.. {
        let clock = (f64::from(tick) * 1000.0 / 12.0) as f32;
        if clock > until_ms {
            break;
        }
        last = build(&at(clock));
    }
    last
}

fn send(kind: u8, flags: u8, text: &str) {
    glyph_event(glyph_event_from_wire(kind, 200.0, 200.0, flags, text, text.chars().count() as u32).expect("wire event"));
}

struct Op {
    code: u8,
    payload: Vec<u8>,
}

/// The list's ops by damage region (0 picture, 1 bar, 2 keys, 3 overlay), each region the ops since the marker before.
fn regions(list: &[u8]) -> [Vec<Op>; 4] {
    let (_, it) = OpIter::new_checked(list, list.len(), u16::MAX).expect("valid MDL1");
    let mut out: [Vec<Op>; 4] = Default::default();
    let mut open = Vec::new();
    for op in it {
        if op.opcode == OP_LAYER_REGION {
            out[usize::from(op.payload[0])].append(&mut open);
        } else {
            open.push(Op { code: op.opcode, payload: op.payload.to_vec() });
        }
    }
    out
}

fn bytes(ops: &[Op]) -> Vec<u8> {
    ops.iter().flat_map(|o| std::iter::once(o.code).chain(o.payload.iter().copied())).collect()
}

fn f32_at(p: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(p[at..at + 4].try_into().expect("4 bytes"))
}

fn u32_at(p: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(p[at..at + 4].try_into().expect("4 bytes"))
}

/// The paper of the built-in 字景 by day (`glyph.meow` deck), as the keys' halos use it.
const PAPER_DAY: u32 = 0xEFE6_DEFF;

#[test]
fn the_picture_lies_under_the_bar_and_the_keys() {
    let _g = serial();
    // A chosen word rises off the bar and the cats stand on the ridge: all of it is in the picture, none over the keys.
    let committed = |flags: u8| {
        glyph_release();
        run_to(1000.0, |c| phone(1, c, false));
        send(5, flags, "你");
        build(&phone(1, 1000.0, false))
    };
    let risen = committed(0b1000);
    let [picture, _, keys, overlay] = regions(&risen);
    assert!(!keys.is_empty(), "the keys are drawn");
    for op in &overlay {
        assert!(op.code == OP_ANIM_TELEMETRY, "only telemetry follows the keys, found op {:#04x}", op.code);
    }
    // Not vacuous: the risen word is in the picture.
    let [still, ..] = regions(&committed(0));
    assert!(bytes(&picture) != bytes(&still), "the word that rose is drawn in the picture, under the keys");
}

#[test]
fn every_legend_and_hint_is_ink_with_a_halo_of_paper() {
    let _g = serial();
    glyph_release();
    let mut l = phone(1, 0.0, false);
    // Labels the hand-cut table lacks (a Zhuyin sign, a full-width mark, a mode label, a Cangjie radical), each with a hint.
    for (k, label) in l.keys.iter_mut().zip(["ㄅ", "，", "拼音", "金"]) {
        k.label = label.into();
        k.icon_id = 0;
        k.role = KeyRole::Character;
        k.hint = "b".into();
    }
    let list = build(&l);
    let [_, _, keys, _] = regions(&list);
    assert!(keys.iter().all(|o| o.code != OP_TEXT), "no legend or hint in plain type over the land");
    for k in &l.keys[..4] {
        let (cx, cy) = (k.x + k.w / 2.0, k.y + k.h / 2.0);
        // The legend's halo: a paper PIXEL_BITS (ink colour paper, no replayer halo) round its middle, or, for a
        // character the built-in type lacks, a pixel-atlas GLYPH_RUN with a paper halo.
        let haloed = keys.iter().any(|o| match o.code {
            OP_PIXEL_BITS => {
                let (x, y, b) = (f32_at(&o.payload, 0), f32_at(&o.payload, 4), f32_at(&o.payload, 8));
                let (cols, rows) = (f32::from(o.payload[20]), f32::from(o.payload[21]));
                u32_at(&o.payload, 12) == PAPER_DAY && (x..x + cols * b).contains(&cx) && (y..y + rows * b).contains(&cy)
            }
            OP_GLYPH_RUN => o.payload[12] == 1 && o.payload[15] == 1 && u32_at(&o.payload, 8) == PAPER_DAY && (f32_at(&o.payload, 28) - cx).abs() < k.w / 2.0,
            _ => false,
        });
        assert!(haloed, "key `{}` has no paper halo", k.label);
    }
    // A held key turns to an ink plate inside a paper rim: two press groups for each key (the return plate has one).
    let presses = keys.iter().filter(|o| o.code == OP_ANIM_KEY).count();
    assert!(presses > l.keys.len(), "a held key's paper rim is its own press group ({presses} groups for {} keys)", l.keys.len());
}

#[test]
fn birds_settle_on_the_words_to_pick_and_leave_with_them() {
    let _g = serial();
    // 山野 has birds. Two worlds alike but for the words on the bar: the birds settle on different words.
    let world = |words: &'static [&'static str], idle_from: Option<f32>, until: f32| {
        glyph_release();
        run_to(until, |c| {
            let mut l = phone(1, c, false);
            if idle_from.is_some_and(|t| c >= t) {
                idle_bar(&mut l);
            } else {
                composing_bar(&mut l, words);
            }
            l
        })
    };
    let short: &[&str] = &["喵", "你", "貓", "天"];
    let long: &[&str] = &["喵", "你好嗎朋友", "小", "今天天氣"];
    let picture = |list: Vec<u8>| bytes(&regions(&list)[0]);
    assert!(picture(world(short, None, 3000.0)) != picture(world(long, None, 3000.0)), "birds settle on the words to pick");
    // Back to the idle row: the birds fly off, and the two pictures are alike again.
    assert!(picture(world(short, Some(3000.0), 7000.0)) == picture(world(long, Some(3000.0), 7000.0)), "the birds leave with the words");
}

#[test]
fn a_commit_within_a_showing_does_not_move_the_picture() {
    let _g = serial();
    // iOS hands its committed distance with every build; within a showing the commit arrives as an event, and the
    // host's number moves only the place at the next show (iOS `GlyphWorld.caughtUp`).
    let after = |distance: i64| {
        glyph_release();
        run_to(1000.0, |c| phone(1, c, false));
        send(2, 0, "");
        send(5, 0, " ");
        build(&LayoutState { glyph_distance: distance, ..phone(1, 1000.0, false) })
    };
    assert!(after(8) == after(0), "the host's distance mid-showing must not move the picture");
}

#[test]
fn a_key_a_layout_rule_moved_takes_neither_its_row_nor_the_legend_size_with_it() {
    let _g = serial();
    // A solved page hands its keys in their drawn frames: q moved down and halved, or a whole row moved.
    let picture = |change: fn(&mut LayoutState)| {
        glyph_release();
        let list = run_to(2000.0, |c| {
            let mut l = phone(1, c, false);
            change(&mut l);
            l
        });
        bytes(&regions(&list)[0])
    };
    let plain = picture(|_| {});
    assert_eq!(phone(1, 0.0, false).keys[0].row, 0);
    let moved_q = picture(|l| {
        let q = &mut l.keys[0];
        q.y += 30.0;
        q.h *= 0.5;
        q.x += 20.0;
    });
    assert!(moved_q == plain, "one moved, resized key does not move 字景's rows or resize its legends");
    // Not vacuous: when the row itself moves, the land follows it.
    let moved_row = picture(|l| l.keys.iter_mut().filter(|k| k.row == 0).for_each(|k| k.y += 30.0));
    assert!(moved_row != plain, "字景 follows the page's rows");
}

#[test]
fn the_idle_row_is_set_apart_from_the_land() {
    let _g = serial();
    // The quick marks and the mode label (a row holding the label holds no words to pick).
    let at = |idle: bool| {
        glyph_release();
        run_to(2000.0, |c| {
            let mut l = phone(1, c, false);
            if idle {
                idle_bar(&mut l);
            }
            l
        })
    };
    assert!(bytes(&regions(&at(true))[0]) != bytes(&regions(&at(false))[0]), "the land thins along the idle row");
}

#[test]
fn a_glitch_tears_the_land_and_the_sun_cuts_the_type() {
    let _g = serial();
    glyph_release();
    run_to(2000.0, |c| phone(1, c, false));
    // "bug" is a secret word: the picture glitches for 22 ticks.
    send(5, 0, "bug");
    let torn = build(&phone(1, 2000.0, false));
    let later = build(&phone(1, 2100.0, false));
    let blends = |list: &[u8]| regions(list)[0].iter().filter(|o| o.code == OP_BLEND_MODE && o.payload[0] == 13).count();
    assert!(blends(&torn) + blends(&later) > 0, "a band of the torn land turns to its negative");
    // 月 has its great sun in the middle of the keyboard: the host is told where to cut its own type.
    glyph_release();
    run_to(4000.0, |c| phone(6, c, false));
    let e = glyph_eclipse().expect("月's sun, formed");
    assert!(e.r > 10.0 && e.horizon > e.y - e.r, "the disc and the land in front of it: {e:?}");
}

/// Shots for eyes (not run by default): `MEOWPUUT_GLYPH_SHOTS=<dir> cargo test -p meowpuut-kdl --features png-export
/// --test glyph_layers -- --ignored`.
#[cfg(feature = "png-export")]
#[test]
#[ignore = "writes PNGs for review"]
fn shots() {
    use meowpuut_kdl::raster::{encode_rgba_png, rasterize_rgba};
    use meowpuut_script::drawlist::FrameState;
    let _g = serial();
    let dir = std::path::PathBuf::from(std::env::var("MEOWPUUT_GLYPH_SHOTS").expect("MEOWPUUT_GLYPH_SHOTS=<dir>"));
    std::fs::create_dir_all(&dir).expect("shot dir");
    let shoot = |name: &str, list: &[u8], frame: &FrameState| {
        let (w, h, rgba) = rasterize_rgba(list, frame, 3.0).expect("raster");
        std::fs::write(dir.join(format!("{name}.png")), encode_rgba_png(w, h, &rgba).expect("png")).expect("write");
    };
    let rest = FrameState { clock_ms: 0.0, ..FrameState::default() };
    let zhuyin = |l: &mut LayoutState| {
        const SIGNS: [&str; 30] = ["ㄅ", "ㄉ", "ˇ", "ˋ", "ㄓ", "ˊ", "˙", "ㄚ", "ㄞ", "ㄢ", "ㄆ", "ㄊ", "ㄍ", "ㄐ", "ㄔ", "ㄗ", "ㄧ", "ㄛ", "ㄟ", "，", "ㄇ", "ㄋ", "ㄎ", "ㄑ", "ㄕ", "ㄘ", "ㄨ", "ㄜ", "ㄠ", "。"];
        for (k, s) in l.keys.iter_mut().filter(|k| k.role == KeyRole::Character).zip(SIGNS) {
            k.label = s.into();
            k.hint = String::new();
        }
        for k in l.keys.iter_mut().filter(|k| k.role == KeyRole::Utility && k.icon_id == 0) {
            k.label = "注音".into();
        }
    };
    for (scene, name) in [(1u8, "mountains"), (6, "moon-sun"), (2, "sea")] {
        for dark in [false, true] {
            let tone = if dark { "dark" } else { "light" };
            glyph_release();
            let idle = run_to(4000.0, |c| {
                let mut l = phone(scene, c, dark);
                idle_bar(&mut l);
                l
            });
            shoot(&format!("{name}-idle-{tone}"), &idle, &rest);
            glyph_release();
            let words = run_to(4000.0, |c| {
                let mut l = phone(scene, c, dark);
                composing_bar(&mut l, &["喵撲", "你好", "小貓", "今天"]);
                l
            });
            shoot(&format!("{name}-words-{tone}"), &words, &rest);
            glyph_release();
            let zy = run_to(4000.0, |c| {
                let mut l = phone(scene, c, dark);
                zhuyin(&mut l);
                l
            });
            shoot(&format!("{name}-zhuyin-{tone}"), &zy, &rest);
        }
    }
    // A held key (q): the ink plate in its paper rim.
    glyph_release();
    let l = phone(1, 4000.0, false);
    let list = run_to(4000.0, |c| phone(1, c, false));
    let mut held = FrameState { clock_ms: 200.0, ..FrameState::default() };
    held.touches[0] = meowpuut_script::drawlist::TouchSlot { key_index: 0, active: true, down_ms: 0.0, up_ms: -1.0 };
    shoot("mountains-held-q", &list, &held);
    let space = l.keys.iter().position(|k| k.role == KeyRole::Space).expect("space") as u16;
    held.touches[0].key_index = space;
    shoot("mountains-held-space", &list, &held);
    // The eclipse: the first row of keys lifted onto 月's sun.
    glyph_release();
    let lifted = |c: f32| {
        let mut l = phone(6, c, false);
        for k in l.keys.iter_mut().filter(|k| k.row == 0) {
            k.y -= 85.0;
        }
        l
    };
    shoot("moon-sun-eclipse", &run_to(4000.0, lifted), &rest);
    // The tear.
    glyph_release();
    run_to(4000.0, |c| phone(1, c, false));
    send(5, 0, "bug");
    shoot("mountains-glitch", &build(&phone(1, 4000.0, false)), &rest);
}

