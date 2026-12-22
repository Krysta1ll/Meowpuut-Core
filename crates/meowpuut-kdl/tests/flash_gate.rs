//! Mew plan v2.1, the flicker gate measured on pixels (WCAG 2.3.1): the lists the emitters write are replayed under
//! typing at several paces and the pictures are counted. Each case is one of the review's counterexamples.

use meowpuut_kdl::builder::{measure_list, measure_lists, Budget, FlashMeter, MeterError, MotionWatch, FLASH_WORK_CAP};
use meowpuut_script::drawlist::{BlendMode, BudgetCfg, Encoder, FillOpts};

const VIEW: (f32, f32) = (402.0, 297.0);

/// A deck of `deck` colour with one tap-triggered timeline (alpha 0 -> 1 -> 0 over `ms`) over `body`.
fn tapped(deck: u32, trigger: u8, ms: f32, body: impl FnOnce(&mut Encoder)) -> Vec<u8> {
    let mut enc = Encoder::new(VIEW.0, VIEW.1, BudgetCfg::KEYBOARD_THEME);
    enc.clear(deck);
    scope(&mut enc, trigger, ms, body);
    enc.finish()
}

fn scope(enc: &mut Encoder, trigger: u8, ms: f32, body: impl FnOnce(&mut Encoder)) {
    assert!(enc.push());
    let alpha = [(0.0f32, 0.0f32.to_bits(), 0u8), (ms * 0.5, 1.0f32.to_bits(), 0), (ms, 0.0f32.to_bits(), 0)];
    assert!(enc.timeline(trigger, ms, &[(5, &alpha)]));
    body(enc);
    enc.pop();
}

fn rate(list: &[u8]) -> f32 {
    let mut budget = Budget::new(FLASH_WORK_CAP, None);
    measure_list(list, &mut budget).expect("measures").report.worst()
}

#[test]
fn a_white_return_flash_is_refused_over_every_deck_it_can_flash_on() {
    // The review's blocker (a white `return flash` was waved through over a mid grey), measured on the picture: a
    // whole-view overlay on every Return. Over a deck as bright as the overlay there is nothing to see, and between two
    // states both above 0.80 WCAG 2.3.1 counts no flash; everywhere else it is refused.
    let cases: [(u32, u32, bool); 8] = [
        (0x808080FF, 0xFFFFFFFF, true),
        (0x808080FF, 0xF0F0F0FF, true),
        (0x808080FF, 0xC0C0C0FF, true),
        (0x202020FF, 0xFFFFFFFF, true),
        (0xC0C0C0FF, 0xFFFFFFFF, true),
        (0xC0C0C0FF, 0xC0C0C0FF, false),
        (0xF0F0F0FF, 0xFFFFFFFF, false),
        (0xFFFFFFFF, 0xFFFFFFFF, false),
    ];
    for (deck, overlay, refused) in cases {
        let list = tapped(deck, 5, 450.0, |e| {
            e.rect(0.0, 0.0, VIEW.0, VIEW.1, overlay, FillOpts::default());
        });
        let r = rate(&list);
        assert_eq!(r > 3.0, refused, "deck {deck:#X}, overlay {overlay:#X}: {r}");
    }
}

/// A variant's share of the budget rations the replay's resolution, not whether it is judged: past the share the list is
/// watched at the coarsest scale while the compile has budget, and refused only when that is spent too.
#[test]
fn a_list_over_its_share_is_still_judged_while_there_is_budget() {
    let list = tapped(0x808080FF, 5, 450.0, |e| {
        e.rect(0.0, 0.0, VIEW.0, VIEW.1, 0xFFFFFFFF, FillOpts::default());
    });
    let seen = measure_lists(&[&list], &mut Budget::new(FLASH_WORK_CAP, None), 1, true).expect("judged");
    assert!(seen.report.worst() > 3.0, "{}", seen.report.worst());
    assert_eq!(measure_lists(&[&list], &mut Budget::new(1, None), 1, true), Err(MeterError::Budget));
}

#[test]
fn one_key_lit_on_every_tap_is_not_a_general_flash_and_a_thin_ring_is_not() {
    let key = tapped(0x808080FF, 2, 300.0, |e| {
        e.rrect(60.0, 120.0, 40.0, 50.0, 8.0, 0xFFFFFFFF, FillOpts::default());
    });
    assert!(rate(&key) <= 3.0, "{}", rate(&key));
    let ring = tapped(0x808080FF, 2, 300.0, |e| {
        e.ellipse(201.0, 150.0, 88.0, 72.0, 0xFFFFFFFF, FillOpts { outline_width: Some(1.4), ..FillOpts::default() });
    });
    assert!(rate(&ring) <= 3.0, "{}", rate(&ring));
}

#[test]
fn several_flashes_on_the_same_tap_add_their_areas() {
    // Four layers each under a third of the area the review's example uses (9 % of the view), flashing on one tap:
    // 36 % together. One alone is not a flash, all four are.
    let (w, h) = (VIEW.0 * 0.3, VIEW.1 * 0.3);
    let layer = |e: &mut Encoder, i: usize| {
        let (x, y) = ((i % 2) as f32 * (w + 4.0) + 10.0, (i / 2) as f32 * (h + 4.0) + 10.0);
        e.rect(x, y, w, h, 0xFFFFFFFF, FillOpts::default());
    };
    let one = tapped(0x808080FF, 2, 300.0, |e| layer(e, 0));
    assert!(rate(&one) <= 3.0, "{}", rate(&one));
    let mut enc = Encoder::new(VIEW.0, VIEW.1, BudgetCfg::KEYBOARD_THEME);
    enc.clear(0x808080FF);
    for i in 0..4 {
        scope(&mut enc, 2, 300.0, |e| layer(e, i));
    }
    assert!(rate(&enc.finish()) > 3.0);
}

#[test]
fn a_transparent_biggest_part_does_not_hide_a_white_one_beside_it() {
    // The largest op is clear (alpha 0); a 37 % white one flashes next to it.
    let list = tapped(0x808080FF, 2, 300.0, |e| {
        e.rect(0.0, 0.0, VIEW.0, VIEW.1, 0xFFFFFF00, FillOpts::default());
        e.rect(0.0, 0.0, VIEW.0 * 0.62, VIEW.1 * 0.62, 0xFFFFFFFF, FillOpts::default());
    });
    assert!(rate(&list) > 3.0, "{}", rate(&list));
}

#[test]
fn stacked_alphas_and_blends_are_in_the_picture() {
    // Two faint layers that each make under 10 % and together over: both are in the replayed picture.
    let faint = |e: &mut Encoder| {
        e.rect(0.0, 0.0, VIEW.0, VIEW.1, 0xFFFFFF30, FillOpts::default());
    };
    let one = tapped(0x404040FF, 2, 300.0, |e| faint(e));
    let mut enc = Encoder::new(VIEW.0, VIEW.1, BudgetCfg::KEYBOARD_THEME);
    enc.clear(0x404040FF);
    for _ in 0..3 {
        scope(&mut enc, 2, 300.0, |e| faint(e));
    }
    assert!(rate(&enc.finish()) >= rate(&one));
    // An additive blend brightens beyond what the colour says.
    let plus = tapped(0x404040FF, 2, 300.0, |e| {
        e.blend_mode(BlendMode::PlusLighter);
        e.rect(0.0, 0.0, VIEW.0, VIEW.1, 0xFFFFFFC0, FillOpts::default());
    });
    assert!(rate(&plus) > 3.0, "{}", rate(&plus));
}

#[test]
fn the_meter_sees_a_checkerboard_its_mean_cannot() {
    let n = 100usize;
    let board = |inv: bool| -> Vec<[u8; 3]> { (0..n).map(|i| [if (((i % 10) + (i / 10)) % 2 == 0) != inv { 255 } else { 0 }; 3]).collect() };
    let mut m = FlashMeter::new(10, 10).unwrap();
    for i in 0..30u32 {
        m.push(i * 50, &board(i % 2 == 1)).unwrap();
    }
    assert!(m.finish().general_per_s > 3.0);
}

#[test]
fn watching_a_file_is_refused_when_its_work_runs_out_and_a_frame_of_the_wrong_size_is_refused() {
    let mut enc = Encoder::new(VIEW.0, VIEW.1, BudgetCfg::KEYBOARD_THEME);
    enc.clear(0x404040FF);
    let list = enc.finish();
    let mut watch = MotionWatch::new(&[("402x297 light".to_string(), &list, VIEW)], (16, 10)).expect("watches");
    let rgba = vec![200u8; 16 * 10 * 4];
    assert_eq!(watch.frame(100.0, 16, 10, &rgba, &mut Budget::new(0, None)), Err(MeterError::Budget));
    assert_eq!(watch.frame(100.0, 8, 10, &rgba, &mut Budget::new(1_000_000_000, None)), Err(MeterError::Frame));
    assert_eq!(watch.frame(100.0, 16, 10, &rgba, &mut Budget::new(1_000_000_000, None)), Ok(()));
}
